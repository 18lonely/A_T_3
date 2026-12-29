//! Đọc thiết bị thật. Mỗi loại một luồng riêng, chỉ mở khi người dùng bật.
//!
//! Hai thư viện khác nhau nên hai hành vi khác nhau:
//! * MIDI (`midir`, WinMM) chạy cả khi app ở dưới nền. Thư viện không báo khi rút dây, nên phải
//!   tự xem danh sách cổng.
//! * Joystick (`gilrs`, Windows Gaming Input) chỉ có tín hiệu khi cửa sổ của app đang được chọn.

use std::{
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use gilrs::{EventType, GilrsBuilder};
use midir::{Ignore, MidiInput, MidiInputConnection};

use crate::{Control, Device, DeviceKind, Signal, SignalRef, Value, read_midi};

/// Rút dây khi đang giữ camera thì phải biết đủ sớm để dừng trong 500 ms (BR-36).
const LOOK: Duration = Duration::from_millis(200);
const JOYSTICK_WAIT: Duration = Duration::from_millis(50);
/// Bộ đọc hỏng thì nghỉ một lúc rồi mở lại.
const AGAIN: Duration = Duration::from_secs(5);

/// Tin từ một thiết bị.
#[derive(Clone, Debug, PartialEq)]
pub enum Reading {
    Found(Device),
    Lost(Device),
    /// Có cổng nhưng không mở được, thường vì chương trình khác đang dùng.
    Busy(Device),
    Signal(Signal),
}

type Tell = Arc<dyn Fn(Reading) + Send + Sync>;

struct Reader {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Reader {
    fn start(run: impl Fn(&AtomicBool) + Send + 'static) -> Self {
        let stop = Arc::<AtomicBool>::default();
        let flag = stop.clone();
        let thread = thread::spawn(move || {
            while !flag.load(Ordering::Acquire) {
                // Lỗi trong trình điều khiển không được làm hỏng app (mục 15.6 của đặc tả).
                let _ = catch_unwind(AssertUnwindSafe(|| run(&flag)));
                let mut rest = AGAIN;
                while !flag.load(Ordering::Acquire) && !rest.is_zero() {
                    thread::sleep(LOOK);
                    rest = rest.saturating_sub(LOOK);
                }
            }
        });
        Self {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Các bộ đọc đang chạy.
pub struct Sources {
    tell: Tell,
    /// `false` là không bao giờ mở thiết bị thật, dùng khi kiểm thử.
    allowed: bool,
    midi: Option<Reader>,
    joystick: Option<Reader>,
}

impl Sources {
    pub fn new(allowed: bool, tell: impl Fn(Reading) + Send + Sync + 'static) -> Self {
        Self {
            tell: Arc::new(tell),
            allowed,
            midi: None,
            joystick: None,
        }
    }

    /// Bật tắt từng loại. Có thể chờ tới vài trăm mili giây để luồng cũ dừng.
    pub fn set(&mut self, midi: bool, joystick: bool) {
        let (midi, joystick) = (midi && self.allowed, joystick && self.allowed);
        if midi != self.midi.is_some() {
            let tell = self.tell.clone();
            self.midi = midi.then(|| Reader::start(move |stop| read_ports(stop, &tell)));
        }
        if joystick != self.joystick.is_some() {
            let tell = self.tell.clone();
            self.joystick = joystick.then(|| Reader::start(move |stop| read_sticks(stop, &tell)));
        }
    }
}

/// Hai bàn cùng loại thì cổng thứ hai mang thêm số, để phân biệt được.
fn unique(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen: BTreeMap<String, u32> = BTreeMap::new();
    names
        .map(|name| {
            let count = seen.entry(name.clone()).or_default();
            *count += 1;
            match count {
                1 => name,
                count => format!("{name} ({count})"),
            }
        })
        .collect()
}

fn read_ports(stop: &AtomicBool, tell: &Tell) {
    let Ok(list) = MidiInput::new("RecMedia Director") else {
        return;
    };
    let mut open: BTreeMap<String, Option<MidiInputConnection<()>>> = BTreeMap::new();
    let device = |name: &str| Device {
        kind: DeviceKind::Midi,
        name: name.to_owned(),
    };
    while !stop.load(Ordering::Acquire) {
        let ports = list.ports();
        let names = unique(ports.iter().map(|p| list.port_name(p).unwrap_or_default()));
        open.retain(|name, _| {
            let still = names.contains(name);
            if !still {
                tell(Reading::Lost(device(name)));
            }
            still
        });
        for (port, name) in ports.iter().zip(&names) {
            if name.is_empty() || open.contains_key(name) {
                continue;
            }
            let from = device(name);
            let (to, source) = (tell.clone(), from.clone());
            let connection = MidiInput::new("RecMedia Director")
                .ok()
                .and_then(|mut input| {
                    input.ignore(Ignore::All);
                    let heard = move |_: u64, bytes: &[u8], _: &mut ()| {
                        if let Some((control, value)) = read_midi(bytes) {
                            let device = source.clone();
                            let from = SignalRef { device, control };
                            to(Reading::Signal(Signal { from, value }));
                        }
                    };
                    input.connect(port, "điều khiển", heard, ()).ok()
                });
            tell(match connection {
                Some(_) => Reading::Found(from),
                None => Reading::Busy(from),
            });
            open.insert(name.clone(), connection);
        }
        thread::sleep(LOOK);
    }
    for name in open.keys() {
        tell(Reading::Lost(device(name)));
    }
}

fn read_sticks(stop: &AtomicBool, tell: &Tell) {
    // Bộ lọc mặc định đổi cần thành nút và có vùng chết riêng, còn `Engine` cần số gốc.
    let builder = GilrsBuilder::new().with_default_filters(false);
    let Ok(mut gilrs) = builder.build() else {
        return;
    };
    let mut names: BTreeMap<usize, String> = BTreeMap::new();
    let device = |name: &str| Device {
        kind: DeviceKind::Joystick,
        name: name.to_owned(),
    };
    loop {
        // Xem lại danh sách mỗi vòng, vì tay cầm cắm sẵn từ trước không phải lúc nào cũng có tin.
        let now: Vec<_> = gilrs
            .gamepads()
            .map(|(id, g)| (id, g.os_name().to_owned()))
            .collect();
        let labels = unique(now.iter().map(|(_, name)| name.clone()));
        let now: BTreeMap<usize, String> = now
            .into_iter()
            .zip(labels)
            .map(|((id, _), name)| (usize::from(id), name))
            .collect();
        for (id, name) in &names {
            if !now.contains_key(id) {
                tell(Reading::Lost(device(name)));
            }
        }
        for (id, name) in &now {
            if !names.contains_key(id) {
                tell(Reading::Found(device(name)));
            }
        }
        names = now;
        if stop.load(Ordering::Acquire) {
            break;
        }
        let mut next = gilrs.next_event_blocking(Some(JOYSTICK_WAIT));
        while let Some(event) = next {
            let signal = match event.event {
                EventType::ButtonPressed(_, code) => Some((
                    Control::Button {
                        code: code.into_u32(),
                    },
                    Value::Press,
                )),
                EventType::ButtonReleased(_, code) => Some((
                    Control::Button {
                        code: code.into_u32(),
                    },
                    Value::Release,
                )),
                EventType::AxisChanged(_, value, code) => Some((
                    Control::Axis {
                        code: code.into_u32(),
                    },
                    Value::Axis(value),
                )),
                _ => None,
            };
            if let (Some((control, value)), Some(name)) =
                (signal, names.get(&usize::from(event.id)))
            {
                let from = SignalRef {
                    device: device(name),
                    control,
                };
                tell(Reading::Signal(Signal { from, value }));
            }
            next = gilrs.next_event();
        }
    }
    for name in names.values() {
        tell(Reading::Lost(device(name)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_identical_devices_get_different_names() {
        let names = ["Bàn A", "Bàn B", "Bàn A"].map(String::from);
        assert_eq!(unique(names.into_iter()), ["Bàn A", "Bàn B", "Bàn A (2)"]);
    }

    /// Ca thử không bao giờ được mở thiết bị của máy đang chạy.
    #[test]
    fn a_locked_source_opens_nothing() {
        let mut sources = Sources::new(false, |reading| panic!("{reading:?}"));
        sources.set(true, true);
        assert!(sources.midi.is_none() && sources.joystick.is_none());
    }
}
