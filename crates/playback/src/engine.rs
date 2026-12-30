use std::{collections::HashMap, sync::Arc};

use domain::{AfterCue, Cue, CueItem, InputRef, ItemBody, Plan, find_function};
use serde::Serialize;
use ts_rs::TS;

mod overlays;

use overlays::Overlays;

/// Mili giây của một đồng hồ chỉ chạy tới, không phải giờ trong ngày.
pub type Ms = u64;

/// Mỗi vòng lặp dài ít nhất chừng này (BR-14).
const SHORTEST_ROUND: Ms = 1000;
/// GO trong khoảng này sau lần trước là bấm đúp (TC-12).
const DOUBLE_GO: Ms = 300;
/// Trễ hơn mức này, ví dụ máy vừa ngủ dậy, thì bỏ lệnh thay vì bắn bù.
const TOO_LATE: Ms = 2000;

/// Các input vMix đang có và độ dài của chúng, theo khóa, hoặc theo số nếu lệnh không có khóa.
#[derive(Default)]
pub struct InputLengths(HashMap<String, Ms>);

impl InputLengths {
    pub fn add(&mut self, key: &str, number: u32, length: Ms) {
        self.0.insert(key.to_owned(), length);
        self.0.insert(number.to_string(), length);
    }

    /// Độ dài của mục thứ `item` trong Video List, tính từ 1.
    pub fn add_item(&mut self, key: &str, number: u32, item: usize, length: Ms) {
        self.0.insert(format!("{key}#{item}"), length);
        self.0.insert(format!("{number}#{item}"), length);
    }

    fn get_item(&self, input: &InputRef, item: &str) -> Option<Ms> {
        let id = match input.key.as_str() {
            "" => &input.number.to_string(),
            key => key,
        };
        self.0.get(&format!("{id}#{}", item.trim())).copied()
    }

    fn get(&self, input: &InputRef) -> Option<Ms> {
        match input.key.as_str() {
            "" => self.0.get(&input.number.to_string()).copied(),
            key => self.0.get(key).copied(),
        }
    }
}

/// Những gì engine cần biết về bên ngoài ở mỗi bước.
pub struct World<'a> {
    pub plan: &'a Plan,
    /// `None` khi chưa từng nối vMix, lúc đó không biết cue nào thiếu input.
    pub inputs: Option<&'a InputLengths>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Phát tiếp nếu đang tạm dừng. Nếu đang nghỉ thì phát từ cue `from`, hoặc cue 1.
    Play {
        from: Option<String>,
    },
    Pause,
    Stop,
    /// `held` là cue đang phát mà người bấm nhìn thấy. Khác với cue đang phát thật thì bỏ qua,
    /// để hai người cùng bấm chỉ đi một cue. Đang nghỉ thì bắt đầu phát từ cue `from`.
    /// Cue Chờ GO còn đang chạy thì GO bỏ phần còn lại của nó và sang cue kế ngay.
    Go {
        held: Option<String>,
        from: Option<String>,
    },
    Jump(String),
    Repeat(bool),
    /// Tới giờ hẹn.
    Tick,
    /// Kế hoạch vừa đổi. Gửi `Tick` với bản cũ trước, để việc đã tới giờ được làm theo bản cũ.
    Replanned,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Entered(Arc<Cue>),
    Run(CueItem),
    /// Bật input ở kênh overlay này, `None` là tắt kênh.
    Overlay {
        channel: u8,
        input: Option<InputRef>,
    },
    /// Đã quá giờ của lệnh quá lâu, không gửi nữa.
    Skipped(CueItem),
    /// Bỏ các lệnh còn xếp hàng.
    CancelPending,
    Ended,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum State {
    #[default]
    Idle,
    Running,
    Paused,
    /// Hết giờ của cue, giữ nguyên hình tới khi GO.
    Holding,
    /// Hết giờ của cue, chạy lại cue tới khi GO.
    Looping,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    pub cue: Option<String>,
    /// Lệnh vừa chạy.
    pub item: Option<String>,
    pub done: usize,
    pub commands: usize,
    /// Cue thiếu input nên không gửi lệnh nào (BR-20).
    pub silent: bool,
    /// `None` khi nghỉ hoặc đang giữ.
    pub remaining: Option<Ms>,
    pub repeat: bool,
}

#[derive(Default)]
pub struct Engine {
    run: Option<Run>,
    repeat: bool,
    last_go: Option<Ms>,
    overlays: Overlays,
}

struct Run {
    /// Bản lúc vào cue. Sửa lệnh của cue đang chạy chỉ có hiệu lực từ lần chạy sau.
    cue: Arc<Cue>,
    steps: Vec<Step>,
    commands_length: Ms,
    silent: bool,
    next: usize,
    phase: Phase,
    /// Thời điểm cue bắt đầu, đã trừ thời gian tạm dừng.
    started: Ms,
    /// Đã chạy được bao lâu khi tạm dừng.
    paused: Option<Ms>,
    /// Thời điểm bắt đầu vòng này của cả chương trình.
    lap: Ms,
}

/// Lệnh thứ `item` của cue chạy khi cue đã đi được `at`.
struct Step {
    item: usize,
    at: Ms,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Running,
    Holding,
    Looping,
}

impl Run {
    fn enter(cue: &Arc<Cue>, inputs: Option<&InputLengths>, started: Ms, lap: Ms) -> Self {
        let mut at = 0;
        let mut steps = Vec::new();
        for (index, item) in cue.items.iter().enumerate() {
            // Ô văn bản và dòng ngắt không bao giờ chạy (BR-21).
            if matches!(item.body, ItemBody::Text | ItemBody::LineBreak) {
                continue;
            }
            steps.push(Step { item: index, at });
            at += hold(item, inputs);
        }
        Self {
            cue: cue.clone(),
            steps,
            commands_length: at,
            silent: inputs.is_some_and(|inputs| waits_for_input(cue, inputs)),
            next: 0,
            phase: Phase::Running,
            started,
            paused: None,
            lap,
        }
    }

    fn elapsed(&self, now: Ms) -> Ms {
        self.paused.unwrap_or(now.saturating_sub(self.started))
    }

    /// Cue kết thúc khi đã đi được bao lâu (BR-13). `current` là cue này trong kế hoạch mới nhất.
    fn end(&self, current: &Cue, closes_lap: bool) -> Ms {
        let mut end = (Ms::from(current.length) * 1000).max(self.commands_length);
        if current.after == AfterCue::LoopUntilGo {
            end = end.max(SHORTEST_ROUND);
        }
        if closes_lap {
            end = end.max((self.lap + SHORTEST_ROUND).saturating_sub(self.started));
        }
        end
    }
}

/// Giữ bao lâu trước khi sang lệnh kế (BR-12). Không biết độ dài thì sang ngay.
fn hold(item: &CueItem, inputs: Option<&InputLengths>) -> Ms {
    let ItemBody::Vmix {
        function,
        input,
        hold_ms,
        params,
        ..
    } = &item.body
    else {
        return 0;
    };
    if let Some(ms) = hold_ms {
        return *ms;
    }
    if !find_function(function).is_some_and(|f| f.puts_on_air()) {
        return 0;
    }
    let length = input.as_ref().and_then(|input| {
        let inputs = inputs?;
        // Độ dài của input là của mục đang chọn, chưa chắc là mục lệnh này sắp đưa lên.
        let chosen = params.get("Value").filter(|_| function == "SelectIndex");
        chosen
            .and_then(|item| inputs.get_item(input, item))
            .or_else(|| inputs.get(input))
    });
    length.filter(|ms| *ms >= 1000).unwrap_or(0)
}

fn waits_for_input(cue: &Cue, inputs: &InputLengths) -> bool {
    cue.items.iter().any(|item| match &item.body {
        ItemBody::Vmix { input, .. } => input.as_ref().is_some_and(|i| inputs.get(i).is_none()),
        _ => false,
    })
}

impl Engine {
    pub fn playing(&self) -> bool {
        self.run.is_some()
    }

    pub fn step(&mut self, event: Event, now: Ms, world: &World) -> Vec<Effect> {
        let mut out = Vec::new();
        let overlays = self.overlays.clone();
        if event == Event::Replanned {
            self.shorten(now, world);
        }
        // Việc đã tới giờ xảy ra trước, rồi mới tới việc người dùng vừa yêu cầu.
        self.settle(now, world, &mut out);
        match event {
            Event::Play { from } => self.play(from, now, world, &mut out),
            Event::Pause => {
                if let Some(run) = &mut self.run
                    && run.phase != Phase::Holding
                    && run.paused.is_none()
                {
                    run.paused = Some(run.elapsed(now));
                }
            }
            Event::Stop => {
                if self.run.is_some() {
                    out.push(Effect::CancelPending);
                    self.end(world, &mut out);
                }
            }
            Event::Go { held, from } => self.go(held, from, now, world, &mut out),
            Event::Jump(id) => self.play(Some(id), now, world, &mut out),
            Event::Repeat(on) => self.repeat = on,
            Event::Tick | Event::Replanned => {}
        }
        self.settle(now, world, &mut out);
        // Kế hoạch có thể vừa đổi: người dùng gán lại input hoặc tắt logo.
        self.set_overlays(world, false, &mut out);
        overlays.simplify(&mut out);
        out
    }

    /// Lệnh overlay của kênh này không chắc đã tới vMix.
    pub fn overlay_unsure(&mut self, channel: u8) {
        self.overlays.unsure(channel);
    }

    /// Vừa nối lại vMix. `on_air` cho biết input có đang hiện ở kênh đó hay không.
    pub fn check_overlays(&mut self, on_air: impl Fn(u8, &InputRef) -> bool) {
        self.overlays.check(on_air);
    }

    /// Lúc cần gọi `step` lần kế, nếu không có việc gì khác xảy ra.
    pub fn next_wake(&self, world: &World) -> Option<Ms> {
        let run = self.run.as_ref()?;
        if run.paused.is_some() || run.phase == Phase::Holding {
            return None;
        }
        let end = self.end_of(run, world)?;
        let step = run.steps.get(run.next).map_or(end, |step| step.at);
        Some(run.started + step.min(end))
    }

    pub fn status(&self, now: Ms, world: &World) -> Status {
        let Some(run) = &self.run else {
            return Status {
                repeat: self.repeat,
                ..Default::default()
            };
        };
        let last = run.next.checked_sub(1).map(|i| run.steps[i].item);
        let end = self.end_of(run, world).unwrap_or(0);
        Status {
            state: match run.phase {
                Phase::Holding => State::Holding,
                _ if run.paused.is_some() => State::Paused,
                Phase::Looping => State::Looping,
                Phase::Running => State::Running,
            },
            cue: Some(run.cue.id.clone()),
            item: last.map(|i| run.cue.items[i].id.clone()),
            done: run.next,
            commands: run.steps.len(),
            silent: run.silent,
            remaining: (run.phase != Phase::Holding).then(|| end.saturating_sub(run.elapsed(now))),
            repeat: self.repeat,
        }
    }

    /// Người dùng vừa rút cue đang chạy xuống ngắn hơn phần đã chạy: cue hết đúng lúc này, chứ
    /// không phải từ trước đó. Nếu không, cue kế bị coi là đã chạy một đoạn và lệnh của nó bị
    /// bỏ vì quá trễ.
    fn shorten(&mut self, now: Ms, world: &World) {
        let Some(run) = &self.run else { return };
        if run.phase != Phase::Running || run.paused.is_some() {
            return;
        }
        if let Some(end) = self.end_of(run, world)
            && run.elapsed(now) > end
            && let Some(run) = &mut self.run
        {
            run.started = now.saturating_sub(end);
        }
    }

    fn end_of(&self, run: &Run, world: &World) -> Option<Ms> {
        let index = position(world.plan, &run.cue.id)?;
        let last = index + 1 == world.plan.cues.len();
        Some(run.end(&world.plan.cues[index], last && self.repeat))
    }

    fn play(&mut self, from: Option<String>, now: Ms, world: &World, out: &mut Vec<Effect>) {
        let from = from.and_then(|id| position(world.plan, &id));
        if let Some(run) = &mut self.run {
            match from {
                Some(index) => {
                    let lap = run.lap;
                    out.push(Effect::CancelPending);
                    self.enter(index, now, lap, world, out);
                }
                None => {
                    if let Some(elapsed) = run.paused.take() {
                        run.started = now.saturating_sub(elapsed);
                    }
                }
            }
        } else if !world.plan.cues.is_empty() {
            self.enter(from.unwrap_or(0), now, now, world, out);
        }
    }

    fn go(
        &mut self,
        held: Option<String>,
        from: Option<String>,
        now: Ms,
        world: &World,
        out: &mut Vec<Effect>,
    ) {
        if self.last_go.is_some_and(|last| now < last + DOUBLE_GO) {
            return;
        }
        match &self.run {
            // Cue đã giữ vừa đi tiếp và chương trình đã hết: đừng phát lại từ đầu.
            None if held.is_some() => {}
            None => {
                self.last_go = Some(now);
                self.play(from, now, world, out);
            }
            Some(run) => {
                let early = run.phase == Phase::Running;
                let waits = !early
                    || position(world.plan, &run.cue.id)
                        .is_some_and(|i| world.plan.cues[i].after == AfterCue::WaitGo);
                let same = held.is_none_or(|id| id == run.cue.id);
                if waits && run.paused.is_none() && same {
                    self.last_go = Some(now);
                    if early {
                        out.push(Effect::CancelPending);
                    }
                    self.leave(now, world, out);
                }
            }
        }
    }

    fn enter(&mut self, index: usize, at: Ms, lap: Ms, world: &World, out: &mut Vec<Effect>) {
        let cue = &world.plan.cues[index];
        out.push(Effect::Entered(cue.clone()));
        self.run = Some(Run::enter(cue, world.inputs, at, lap));
        // Overlay bật trước các lệnh của cue (BR-11).
        self.set_overlays(world, true, out);
    }

    fn end(&mut self, world: &World, out: &mut Vec<Effect>) {
        self.run = None;
        self.set_overlays(world, true, out);
        out.push(Effect::Ended);
    }

    fn set_overlays(&mut self, world: &World, entering: bool, out: &mut Vec<Effect>) {
        // Cue đang chạy dùng bản lúc vào cue, giống các lệnh của nó.
        // Cue thiếu input không đổi hình, nên cũng không bật bảng tên lên hình của cue khác.
        let nothing = Cue::default();
        let cue = self.run.as_ref();
        let cue = cue.map(|run| if run.silent { &nothing } else { &*run.cue });
        self.overlays
            .set(cue, world.plan, world.inputs, entering, out);
    }

    /// Sang cue kế. `at` là đúng lúc cue này hết, nên sai số không cộng dồn qua các cue.
    fn leave(&mut self, at: Ms, world: &World, out: &mut Vec<Effect>) {
        let Some(run) = &self.run else { return };
        let lap = run.lap;
        let next = position(world.plan, &run.cue.id).map_or(0, |i| i + 1);
        if next < world.plan.cues.len() {
            self.enter(next, at, lap, world, out);
        } else if self.repeat && next > 0 {
            self.enter(0, at, at, world, out);
        } else {
            self.end(world, out);
        }
    }

    /// Làm mọi việc đã tới giờ, tính tới `now`.
    fn settle(&mut self, now: Ms, world: &World, out: &mut Vec<Effect>) {
        while let Some(run) = &self.run {
            if run.paused.is_some() {
                return;
            }
            let Some(end) = self.end_of(run, world) else {
                // Cue đang chạy không còn trong kế hoạch.
                out.push(Effect::CancelPending);
                self.end(world, out);
                return;
            };
            let run = self.run.as_mut().expect("vừa kiểm ở trên");
            let elapsed = run.elapsed(now);
            while let Some(step) = run.steps.get(run.next).filter(|s| s.at <= elapsed) {
                if !run.silent {
                    let item = run.cue.items[step.item].clone();
                    out.push(match elapsed - step.at > TOO_LATE {
                        true => Effect::Skipped(item),
                        false => Effect::Run(item),
                    });
                }
                run.next += 1;
            }

            let index = position(world.plan, &run.cue.id).expect("vừa kiểm ở trên");
            let after = world.plan.cues[index].after;
            let over = elapsed >= end;
            match (run.phase, after) {
                (Phase::Holding, AfterCue::WaitGo) => return,
                // Vừa tắt Chờ khi đang giữ hoặc đang lặp: đi tiếp ngay (BR-15).
                (Phase::Holding | Phase::Looping, AfterCue::Continue) => {
                    self.leave(now, world, out);
                }
                (Phase::Holding, AfterCue::LoopUntilGo) => {
                    run.phase = Phase::Looping;
                    run.next = 0;
                    run.started = now;
                }
                (Phase::Running | Phase::Looping, _) if !over => return,
                (_, AfterCue::Continue) => {
                    let at = run.started + end;
                    self.leave(at, world, out);
                }
                (_, AfterCue::WaitGo) => {
                    run.phase = Phase::Holding;
                    return;
                }
                (_, AfterCue::LoopUntilGo) => {
                    let at = run.started + end;
                    run.phase = Phase::Looping;
                    run.next = 0;
                    // Máy vừa ngủ dậy thì bắt đầu vòng mới, không chạy bù các vòng đã lỡ.
                    run.started = if now - at > TOO_LATE { now } else { at };
                }
            }
        }
    }
}

fn position(plan: &Plan, id: &str) -> Option<usize> {
    plan.cues.iter().position(|cue| cue.id == id)
}

#[cfg(test)]
mod tests;
