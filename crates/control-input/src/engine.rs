//! Đổi tín hiệu thành việc cần làm. Không đọc thiết bị, không đọc đồng hồ.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    time::{Duration, Instant},
};

use serde::Serialize;
use ts_rs::TS;

use crate::{
    Action, ActionGroup, ActionKind, Assignment, ControlSetup, Device, Signal, SignalMode,
    SignalRef, Value,
};

/// Đang giữ camera hoặc shuttle thì phải nhắc lại đều, vì bên nhận tự dừng khi không còn nghe gì.
pub const KEEP: Duration = Duration::from_millis(120);
/// Chờ người dùng thao tác khi đang học tín hiệu.
const LEARN: Duration = Duration::from_secs(20);
/// Cần rẻ tiền không về đúng giữa, nên bỏ qua một khoảng nhỏ.
const DEAD: f32 = 0.12;
/// Cần phải đi xa hơn mức này so với lúc bắt đầu học mới tính là đã chọn.
const CLEAR: f32 = 0.5;
/// Cần dùng như nút: qua mức này là bấm, về dưới mức kia mới tính lần sau.
const PRESSED: f32 = 0.6;
const RELEASED: f32 = 0.4;

/// Việc cần làm.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Trigger(Action),
    /// Đặt mức 0–100.
    Level(Action, u8),
    /// Cộng thêm chừng này.
    Nudge(Action, i32),
    /// Toàn bộ những gì thiết bị đang giữ trên một camera: pan, tilt, zoom, focus.
    Hold {
        camera: Option<String>,
        values: [f32; 4],
    },
    /// −6 đến 6, 0 là thả.
    Shuttle(i8),
    Jog(i32),
}

/// Kết quả học tín hiệu.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Learned {
    pub signal: SignalRef,
}

#[derive(Default)]
struct Held {
    /// Đóng góp của từng phép gán, theo mã.
    parts: BTreeMap<String, Part>,
}

#[derive(Clone)]
struct Part {
    camera: Option<String>,
    axis: usize,
    value: f32,
}

#[derive(Default)]
pub struct Engine {
    setup: ControlSetup,
    /// Giá trị gần nhất của từng núm và cần.
    last: HashMap<SignalRef, f32>,
    /// Cần đang được coi là nút đã bấm, kèm phía.
    pushed: HashSet<(SignalRef, bool)>,
    held: HashMap<Device, Held>,
    shuttle: HashMap<Device, i8>,
    /// Phần lẻ của núm xoay tương đối, theo mã phép gán.
    rest: HashMap<String, f32>,
    learning: Option<Instant>,
    /// Tín hiệu vừa học, bỏ qua tới khi nút được nhả.
    quiet: HashSet<SignalRef>,
    keep_at: Option<Instant>,
}

impl Engine {
    pub fn setup(&self) -> &ControlSetup {
        &self.setup
    }

    /// Thay danh sách phép gán. Thả mọi thứ đang giữ, vì phép gán cũ có thể không còn.
    pub fn set_setup(&mut self, setup: ControlSetup) -> Vec<(Device, Effect)> {
        let effects = self.release_all();
        self.setup = setup;
        self.pushed.clear();
        self.rest.clear();
        effects
    }

    pub fn learning(&self) -> bool {
        self.learning.is_some()
    }

    /// Bắt đầu hoặc thôi chờ tín hiệu. Trong lúc chờ thì không tín hiệu nào chạy lệnh.
    pub fn learn(&mut self, on: bool, now: Instant) -> Vec<(Device, Effect)> {
        self.learning = on.then_some(now + LEARN);
        match on {
            true => self.release_all(),
            false => Vec::new(),
        }
    }

    /// Lúc phải gọi [`Engine::tick`].
    pub fn next_tick(&self) -> Option<Instant> {
        [self.keep_at, self.learning].into_iter().flatten().min()
    }

    /// Nhắc lại những gì đang giữ.
    pub fn tick(&mut self, now: Instant) -> Vec<(Device, Effect)> {
        if self.learning.is_some_and(|until| until <= now) {
            self.learning = None;
        }
        if self.keep_at.is_none_or(|at| at > now) {
            return Vec::new();
        }
        let mut effects = Vec::new();
        for (device, held) in &self.held {
            effects.extend(held.effects(None).map(|effect| (device.clone(), effect)));
        }
        for (device, step) in self.shuttle.iter().filter(|(_, step)| **step != 0) {
            effects.push((device.clone(), Effect::Shuttle(*step)));
        }
        self.keep_at = (!effects.is_empty()).then_some(now + KEEP);
        effects
    }

    /// Thiết bị bị rút, hoặc app không còn nghe được nó: thả mọi thứ nó đang giữ (BR-36).
    pub fn lost(&mut self, which: impl Fn(&Device) -> bool) -> Vec<(Device, Effect)> {
        let mut effects = Vec::new();
        self.held.retain(|device, held| {
            if !which(device) {
                return true;
            }
            let cameras: HashSet<_> = held.parts.values().map(|p| p.camera.clone()).collect();
            effects.extend(cameras.into_iter().map(|camera| {
                let values = [0.0; 4];
                (device.clone(), Effect::Hold { camera, values })
            }));
            false
        });
        self.shuttle.retain(|device, step| {
            if which(device) && *step != 0 {
                effects.push((device.clone(), Effect::Shuttle(0)));
            }
            !which(device)
        });
        self.pushed.retain(|(signal, _)| !which(&signal.device));
        self.last.retain(|signal, _| !which(&signal.device));
        effects
    }

    /// Thiết bị này đang giữ gì đó.
    pub fn holds(&self, device: &Device) -> bool {
        self.held.contains_key(device) || self.shuttle.get(device).is_some_and(|s| *s != 0)
    }

    pub fn holding(&self) -> bool {
        !self.held.is_empty() || self.shuttle.values().any(|step| *step != 0)
    }

    fn release_all(&mut self) -> Vec<(Device, Effect)> {
        let last = std::mem::take(&mut self.last);
        let effects = self.lost(|_| true);
        // Vẫn nhớ cần đang ở đâu, để học tín hiệu không nhận nhầm cần đang lệch sẵn.
        self.last = last;
        effects
    }

    /// Nhận một tín hiệu.
    pub fn feed(
        &mut self,
        signal: &Signal,
        now: Instant,
    ) -> (Option<Learned>, Vec<(Device, Effect)>) {
        let from = &signal.from;
        let number = match signal.value {
            Value::Level(v) | Value::Axis(v) => v,
            Value::Press => 1.0,
            Value::Release => 0.0,
        };
        let before = self.last.insert(from.clone(), number);
        if self.learning.is_some() {
            let chosen = match signal.value {
                Value::Press => true,
                Value::Release => false,
                Value::Level(v) => before.is_none_or(|old| (old - v).abs() > 0.001),
                Value::Axis(v) => {
                    let start = before.unwrap_or(0.0);
                    // Mỗi lần nhích nhỏ thì vẫn so với chỗ bắt đầu, không so với lần trước.
                    let far = (v - start).abs() > CLEAR;
                    if !far {
                        self.last.insert(from.clone(), start);
                    }
                    far
                }
            };
            if !chosen {
                return (None, Vec::new());
            }
            self.learning = None;
            self.quiet.insert(from.clone());
            let signal = from.clone();
            return (Some(Learned { signal }), Vec::new());
        }
        if self.quiet.contains(from) {
            let resting = match signal.value {
                Value::Press => false,
                Value::Release | Value::Level(_) => true,
                Value::Axis(v) => v.abs() < DEAD,
            };
            if !resting {
                return (None, Vec::new());
            }
            self.quiet.remove(from);
        }
        let matching: Vec<Assignment> = {
            let list = self.setup.assignments.iter();
            let mine = list.filter(|a| a.enabled && a.signal.as_ref() == Some(from));
            mine.cloned().collect()
        };
        let mut effects = Vec::new();
        for assignment in matching {
            let Some(spec) = assignment.action.spec() else {
                continue;
            };
            if assignment.action.incomplete() {
                continue;
            }
            match spec.kind {
                ActionKind::Trigger => self.trigger(&assignment, signal, before, &mut effects),
                ActionKind::Level => self.level(&assignment, signal.value, &mut effects),
                ActionKind::Steps => self.jog(&assignment, signal.value, before, &mut effects),
                ActionKind::Hold | ActionKind::Axis => {
                    self.hold(&assignment, spec.kind, signal, now, &mut effects);
                }
            }
        }
        let device = &from.device;
        let effects = effects.into_iter().map(|e| (device.clone(), e)).collect();
        (None, effects)
    }

    fn trigger(
        &mut self,
        assignment: &Assignment,
        signal: &Signal,
        before: Option<f32>,
        effects: &mut Vec<Effect>,
    ) {
        let fire = match signal.value {
            Value::Press => true,
            Value::Release => false,
            Value::Level(v) => match assignment.mode.steps(v) {
                Some(steps) if assignment.invert => steps < 0,
                Some(steps) => steps > 0,
                // Nút của nhiều bàn MIDI gửi CC 127 lúc bấm và 0 lúc nhả.
                None => v > 0.5 && before.is_none_or(|old| old <= 0.5),
            },
            Value::Axis(v) => {
                let push = if assignment.invert { -v } else { v };
                let key = (signal.from.clone(), assignment.invert);
                if push < RELEASED {
                    self.pushed.remove(&key);
                    false
                } else {
                    push > PRESSED && self.pushed.insert(key)
                }
            }
        };
        if fire {
            effects.push(Effect::Trigger(assignment.action.clone()));
        }
    }

    fn whole_steps(&mut self, assignment: &Assignment, steps: f32) -> i32 {
        let way = if assignment.invert { -1.0 } else { 1.0 };
        let rest = self.rest.entry(assignment.id.clone()).or_default();
        *rest += steps * assignment.sensitivity * way;
        let whole = rest.trunc();
        *rest -= whole;
        whole as i32
    }

    fn level(&mut self, assignment: &Assignment, value: Value, effects: &mut Vec<Effect>) {
        let action = assignment.action.clone();
        let level = match value {
            Value::Level(v) => match assignment.mode.steps(v) {
                Some(steps) => {
                    let steps = self.whole_steps(assignment, steps as f32);
                    if steps != 0 {
                        effects.push(Effect::Nudge(action, steps));
                    }
                    return;
                }
                None => v,
            },
            Value::Axis(v) => (v + 1.0) / 2.0,
            // Nút không cho biết mức nào.
            Value::Press | Value::Release => return,
        };
        let level = if assignment.invert {
            1.0 - level
        } else {
            level
        };
        let level = (level.clamp(0.0, 1.0) * 100.0).round() as u8;
        effects.push(Effect::Level(action, level));
    }

    fn jog(
        &mut self,
        assignment: &Assignment,
        value: Value,
        before: Option<f32>,
        effects: &mut Vec<Effect>,
    ) {
        let steps = match value {
            Value::Level(v) => match assignment.mode.steps(v) {
                Some(steps) => steps as f32,
                // Núm có vị trí: đi thêm bao nhiêu thì nhích bấy nhiêu.
                None => before.map_or(0.0, |old| ((v - old) * 127.0).round()),
            },
            Value::Press => 1.0,
            Value::Release | Value::Axis(_) => return,
        };
        let steps = self.whole_steps(assignment, steps);
        if steps != 0 {
            effects.push(Effect::Jog(steps));
        }
    }

    fn hold(
        &mut self,
        assignment: &Assignment,
        kind: ActionKind,
        signal: &Signal,
        now: Instant,
        effects: &mut Vec<Effect>,
    ) {
        if assignment.mode != SignalMode::Absolute {
            // Núm xoay vô tận không có điểm giữa, nên không biết lúc nào là thả.
            return;
        }
        let two_sided = kind == ActionKind::Axis;
        let raw = match signal.value {
            Value::Press => 1.0,
            Value::Release => 0.0,
            Value::Axis(v) => v,
            Value::Level(v) if two_sided => v * 2.0 - 1.0,
            Value::Level(v) => v,
        };
        let raw = if assignment.invert { -raw } else { raw };
        let beyond = (raw.abs() - DEAD).max(0.0) / (1.0 - DEAD);
        let mut value = (beyond * assignment.sensitivity).min(1.0) * raw.signum();
        if !two_sided {
            value = value.max(0.0);
        }
        let device = &signal.from.device;
        if assignment.action.group == ActionGroup::Replay {
            let step = (value * 6.0).round() as i8;
            if self.shuttle.insert(device.clone(), step).unwrap_or(0) != step {
                effects.push(Effect::Shuttle(step));
                self.keep_at.get_or_insert(now + KEEP);
            }
            return;
        }
        let (axis, way) = match assignment.action.name.as_str() {
            "pan" | "right" => (0, 1.0),
            "left" => (0, -1.0),
            "tilt" | "up" => (1, 1.0),
            "down" => (1, -1.0),
            "zoom" | "zoomin" => (2, 1.0),
            "zoomout" => (2, -1.0),
            _ => return,
        };
        let camera = assignment.action.camera.clone();
        let held = self.held.entry(device.clone()).or_default();
        let part = Part {
            camera: camera.clone(),
            axis,
            value: value * way,
        };
        let old = match value == 0.0 {
            true => held.parts.remove(&assignment.id),
            false => held.parts.insert(assignment.id.clone(), part),
        };
        if old.map_or(0.0, |part| part.value) != value * way {
            // Luôn báo cả camera, kể cả khi mọi trục vừa về 0: đó chính là lệnh dừng.
            effects.extend(held.effects(Some(&camera)));
            self.keep_at.get_or_insert(now + KEEP);
        }
        if held.parts.is_empty() {
            self.held.remove(device);
        }
    }
}

impl Held {
    /// Những gì đang giữ, gộp theo camera. `only` là chỉ camera đó, kể cả khi không còn giữ gì.
    fn effects(&self, only: Option<&Option<String>>) -> impl Iterator<Item = Effect> + use<> {
        let mut cameras: BTreeMap<Option<String>, [f32; 4]> = BTreeMap::new();
        if let Some(camera) = only {
            cameras.insert(camera.clone(), [0.0; 4]);
        }
        for part in self.parts.values() {
            if only.is_none_or(|camera| *camera == part.camera) {
                let values = cameras.entry(part.camera.clone()).or_default();
                values[part.axis] = (values[part.axis] + part.value).clamp(-1.0, 1.0);
            }
        }
        let effects = cameras.into_iter();
        effects.map(|(camera, values)| Effect::Hold { camera, values })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Control, DeviceKind};

    const LEFT_X: Control = Control::Axis { code: 1 };
    const RIGHT_X: Control = Control::Axis { code: 4 };
    const KNOB: Control = Control::Cc {
        channel: 1,
        number: 20,
    };

    fn device(kind: DeviceKind) -> Device {
        Device {
            kind,
            name: "Thử".into(),
        }
    }

    fn from(control: Control) -> SignalRef {
        let kind = match control {
            Control::Button { .. } | Control::Axis { .. } => DeviceKind::Joystick,
            _ => DeviceKind::Midi,
        };
        SignalRef {
            device: device(kind),
            control,
        }
    }

    fn signal(control: Control, value: Value) -> Signal {
        Signal {
            from: from(control),
            value,
        }
    }

    fn assign(control: Control, group: ActionGroup, name: &str) -> Assignment {
        Assignment {
            id: format!("{group:?} {name}"),
            enabled: true,
            signal: Some(from(control)),
            action: Action::new(group, name),
            mode: SignalMode::Absolute,
            sensitivity: 1.0,
            invert: false,
        }
    }

    fn engine(assignments: Vec<Assignment>) -> Engine {
        let mut engine = Engine::default();
        engine.set_setup(ControlSetup {
            assignments,
            ..Default::default()
        });
        engine
    }

    fn feed(engine: &mut Engine, control: Control, value: Value) -> Vec<Effect> {
        let (learned, effects) = engine.feed(&signal(control, value), Instant::now());
        assert_eq!(learned, None);
        effects.into_iter().map(|(_, effect)| effect).collect()
    }

    fn hold(values: [f32; 4]) -> Effect {
        Effect::Hold {
            camera: None,
            values,
        }
    }

    /// FR-55: trục trái và trục phải làm hai việc khác nhau, cùng lúc.
    #[test]
    fn two_sticks_do_two_things_at_once() {
        let mut engine = engine(vec![
            assign(LEFT_X, ActionGroup::Ptz, "pan"),
            assign(RIGHT_X, ActionGroup::Ptz, "zoom"),
        ]);
        let left = feed(&mut engine, LEFT_X, Value::Axis(1.0));
        assert_eq!(left, [hold([1.0, 0.0, 0.0, 0.0])]);
        let both = feed(&mut engine, RIGHT_X, Value::Axis(-1.0));
        assert_eq!(both, [hold([1.0, 0.0, -1.0, 0.0])]);
        // Lò xo đưa cần trái về giữa, hơi lệch: pan dừng, zoom chạy tiếp.
        let one = feed(&mut engine, LEFT_X, Value::Axis(0.08));
        assert_eq!(one, [hold([0.0, 0.0, -1.0, 0.0])]);
        let none = feed(&mut engine, RIGHT_X, Value::Axis(0.0));
        assert_eq!(none, [hold([0.0; 4])]);
        assert!(!engine.holding());
    }

    #[test]
    fn a_held_stick_is_repeated_until_the_device_is_gone() {
        let mut engine = engine(vec![assign(LEFT_X, ActionGroup::Ptz, "pan")]);
        let start = Instant::now();
        engine.feed(&signal(LEFT_X, Value::Axis(-1.0)), start);
        assert_eq!(engine.next_tick(), Some(start + KEEP));
        assert!(engine.tick(start + KEEP / 2).is_empty());
        for beat in 1..5 {
            let effects = engine.tick(start + KEEP * beat);
            assert_eq!(effects.len(), 1);
            assert_eq!(effects[0].1, hold([-1.0, 0.0, 0.0, 0.0]));
        }
        // Rút tay cầm: có đúng một lệnh dừng, rồi không nhắc nữa.
        let stick = device(DeviceKind::Joystick);
        assert!(engine.holds(&stick));
        let effects = engine.lost(|device| *device == stick);
        assert_eq!(effects, [(stick, hold([0.0; 4]))]);
        assert!(engine.tick(start + KEEP * 9).is_empty());
        assert_eq!(engine.next_tick(), None);
    }

    #[test]
    fn buttons_hold_and_triggers_fire_once() {
        let button = Control::Button { code: 7 };
        let note = Control::Note {
            channel: 1,
            number: 36,
        };
        let mut engine = engine(vec![
            assign(button, ActionGroup::Ptz, "left"),
            assign(note, ActionGroup::Plan, "go"),
            assign(KNOB, ActionGroup::Vmix, "cut"),
            assign(RIGHT_X, ActionGroup::Ptz, "camnext"),
        ]);
        let left = feed(&mut engine, button, Value::Press);
        assert_eq!(left, [hold([-1.0, 0.0, 0.0, 0.0])]);
        assert_eq!(feed(&mut engine, button, Value::Release), [hold([0.0; 4])]);
        let go = Effect::Trigger(Action::new(ActionGroup::Plan, "go"));
        assert_eq!(feed(&mut engine, note, Value::Press), [go]);
        assert!(feed(&mut engine, note, Value::Release).is_empty());
        // Nút gửi CC 127 rồi 0: một lần bấm, một lệnh.
        let values = [1.0, 1.0, 0.0, 1.0].map(Value::Level);
        let fired = values.map(|v| feed(&mut engine, KNOB, v).len());
        assert_eq!(fired, [1, 0, 0, 1]);
        // Cần dùng như nút: rung quanh ngưỡng không bấm nhiều lần.
        let values = [0.65, 0.55, 0.7, 0.3, 0.65, -1.0].map(Value::Axis);
        let fired = values.map(|v| feed(&mut engine, RIGHT_X, v).len());
        assert_eq!(fired, [1, 0, 0, 0, 1, 0]);
    }

    #[test]
    fn faders_encoders_and_sensitivity() {
        let master = assign(KNOB, ActionGroup::Audio, "master");
        let mut one = engine(vec![master.clone()]);
        let level = |level| Effect::Level(master.action.clone(), level);
        assert_eq!(feed(&mut one, KNOB, Value::Level(1.0)), [level(100)]);
        assert_eq!(
            feed(&mut one, KNOB, Value::Level(64.0 / 127.0)),
            [level(50)]
        );
        let relative = Assignment {
            mode: SignalMode::Twos,
            sensitivity: 0.5,
            ..master.clone()
        };
        let mut one = engine(vec![relative.clone()]);
        let nudge = |steps| Effect::Nudge(master.action.clone(), steps);
        let raw = |raw: u8| Value::Level(f32::from(raw) / 127.0);
        // Độ nhạy 0,5: hai nấc mới được một bước, phần lẻ không mất.
        assert!(feed(&mut one, KNOB, raw(1)).is_empty());
        assert_eq!(feed(&mut one, KNOB, raw(1)), [nudge(1)]);
        assert_eq!(feed(&mut one, KNOB, raw(124)), [nudge(-2)]);
        let mut one = engine(vec![Assignment {
            sensitivity: 3.0,
            invert: true,
            ..relative
        }]);
        assert_eq!(feed(&mut one, KNOB, raw(2)), [nudge(-6)]);

        // Cần nhạy gấp đôi thì nửa hành trình đã hết tốc.
        let fast = Assignment {
            sensitivity: 2.0,
            ..assign(LEFT_X, ActionGroup::Ptz, "tilt")
        };
        let mut one = engine(vec![fast]);
        assert_eq!(
            feed(&mut one, LEFT_X, Value::Axis(0.6)),
            [hold([0.0, 1.0, 0.0, 0.0])]
        );
        let jog = Assignment {
            mode: SignalMode::Offset,
            ..assign(KNOB, ActionGroup::Replay, "jog")
        };
        let mut one = engine(vec![jog]);
        assert_eq!(feed(&mut one, KNOB, raw(62)), [Effect::Jog(-2)]);
    }

    #[test]
    fn shuttle_springs_back() {
        let mut engine = engine(vec![assign(LEFT_X, ActionGroup::Replay, "shuttle")]);
        let seen = [1.0, 1.0, 0.5, 0.0].map(|v| feed(&mut engine, LEFT_X, Value::Axis(v)));
        assert_eq!(seen[0], [Effect::Shuttle(6)]);
        assert!(seen[1].is_empty());
        assert_eq!(seen[2], [Effect::Shuttle(3)]);
        assert_eq!(seen[3], [Effect::Shuttle(0)]);
    }

    #[test]
    fn learning_picks_what_the_user_moved() {
        let mut engine = engine(vec![assign(LEFT_X, ActionGroup::Ptz, "pan")]);
        let now = Instant::now();
        // Cần phải đang nằm lệch sẵn 0,4, cần trái đang bị giữ.
        engine.feed(&signal(RIGHT_X, Value::Axis(0.4)), now);
        engine.feed(&signal(LEFT_X, Value::Axis(1.0)), now);
        let effects = engine.learn(true, now);
        assert_eq!(effects[0].1, hold([0.0; 4]), "bắt đầu học thì thả camera");
        for value in [0.45, 0.5, 0.38] {
            let (learned, effects) = engine.feed(&signal(RIGHT_X, Value::Axis(value)), now);
            assert!(learned.is_none() && effects.is_empty());
        }
        // Nhích từng chút một vẫn nhận ra khi đã đi đủ xa.
        let mut found = None;
        for step in 1..20 {
            let value = 0.4 - step as f32 * 0.1;
            let signal = signal(RIGHT_X, Value::Axis(value.max(-1.0)));
            found = engine.feed(&signal, now).0;
            if found.is_some() {
                break;
            }
        }
        assert_eq!(found.unwrap().signal, from(RIGHT_X));
        assert!(!engine.learning());

        // Nút vừa học, còn đang bấm thì chưa chạy lệnh của phép gán mới.
        let button = Control::Button { code: 2 };
        engine.learn(true, now);
        let learned = engine.feed(&signal(button, Value::Press), now).0;
        assert_eq!(learned.unwrap().signal, from(button));
        engine.set_setup(ControlSetup {
            assignments: vec![assign(button, ActionGroup::Plan, "go")],
            ..Default::default()
        });
        assert!(feed(&mut engine, button, Value::Press).is_empty());
        assert!(feed(&mut engine, button, Value::Release).is_empty());
        assert_eq!(feed(&mut engine, button, Value::Press).len(), 1);

        // Không ai chạm vào gì thì tự thôi chờ.
        engine.learn(true, now);
        engine.tick(now + LEARN);
        assert!(!engine.learning());
    }
}
