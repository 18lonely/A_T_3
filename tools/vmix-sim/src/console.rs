//! Âm lượng, đầu ra và replay của show giả lập.

use std::{fmt::Write, time::Instant};

/// Một fader. `SetVolumeFade` đổi dần theo thời gian như vMix.
pub struct Fader {
    from: f64,
    to: f64,
    since: Instant,
    ms: u32,
    /// Mức vừa đẩy qua `ACTS`.
    announced: u8,
}

impl Fader {
    pub fn new(level: u8) -> Self {
        Self {
            from: level.into(),
            to: level.into(),
            since: Instant::now(),
            ms: 0,
            announced: level,
        }
    }

    /// Mức lúc này, 0–100 theo thang của fader.
    pub fn level(&self) -> f64 {
        let passed = self.since.elapsed().as_secs_f64() * 1000.0;
        match passed / f64::from(self.ms) {
            part if part < 1.0 => self.from + (self.to - self.from) * part,
            _ => self.to,
        }
    }

    pub fn target(&self) -> u8 {
        self.to.round() as u8
    }

    pub fn fading(&self) -> bool {
        self.since.elapsed().as_millis() < u128::from(self.ms)
    }

    /// `"80"` hoặc `"80,500"`.
    pub fn set(&mut self, value: Option<&str>, stubborn: bool) -> Result<(), String> {
        let bad = || "Sai âm lượng".to_owned();
        let (level, ms) = match value.ok_or_else(bad)?.split_once(',') {
            Some((level, ms)) => (level, ms.parse().map_err(|_| bad())?),
            None => (value.unwrap_or_default(), 0),
        };
        let level: f64 = level.parse().map_err(|_| bad())?;
        if !(0.0..=100.0).contains(&level) {
            return Err(bad());
        }
        if stubborn && self.fading() {
            return Ok(());
        }
        *self = Self {
            from: self.level(),
            to: level,
            since: Instant::now(),
            ms,
            announced: self.announced,
        };
        Ok(())
    }

    /// `Some` khi mức đã khác lần báo trước.
    pub fn moved(&mut self) -> Option<f64> {
        let now = self.level().round() as u8;
        (std::mem::replace(&mut self.announced, now) != now)
            .then(|| amplitude(self.level()) / 100.0)
    }

    /// Hai thuộc tính đồng hồ mức: tiếng giả dao động theo thời gian, nhỏ dần theo fader.
    pub fn meters(&self, seed: usize, clock: Instant, audible: bool) -> String {
        let t = clock.elapsed().as_secs_f64() * 7.0 + seed as f64 * 1.7;
        let level = |shift: f64| {
            let wave = 0.55 + 0.3 * (t + shift).sin() + 0.15 * (t * 2.7 + shift).sin();
            match audible {
                true => amplitude(self.level()) / 100.0 * wave.clamp(0.0, 1.0).powi(3),
                false => 0.0,
            }
        };
        format!("meterF1=\"{}\" meterF2=\"{}\"", level(0.0), level(0.6))
    }
}

/// Như vMix: `volume` trong XML là biên độ 0–100, không phải vị trí fader.
pub fn amplitude(level: f64) -> f64 {
    (level / 100.0).powi(4) * 100.0
}

pub struct Output {
    /// Tên hàm đặt nguồn, bỏ `Set`.
    pub name: &'static str,
    kind: &'static str,
    number: u8,
    pub source: String,
    pub mix: usize,
    pub input: usize,
}

/// Theo vMix 30.0.0.44: tám đầu ra, hai fullscreen, không có External riêng.
pub fn outputs() -> Vec<Output> {
    [
        ("", "output", 1),
        ("Output2", "output", 2),
        ("Output3", "output", 3),
        ("Output4", "output", 4),
        ("Output5", "output", 5),
        ("Output6", "output", 6),
        ("Output7", "output", 7),
        ("Output8", "output", 8),
        ("OutputFullscreen", "fullscreen", 1),
        ("OutputFullscreen2", "fullscreen", 2),
    ]
    .into_iter()
    .map(|(name, kind, number)| Output {
        name,
        kind,
        number,
        source: "Output".into(),
        mix: 0,
        input: 0,
    })
    .collect()
}

impl Output {
    pub fn xml(&self) -> String {
        // vMix chỉ ghi thuộc tính nào đang có ý nghĩa.
        let mut extra = match self.source.as_str() {
            "Mix" => format!(" mix=\"{}\"", self.mix),
            "Input" => format!(" inputNumber=\"{}\"", self.input),
            _ => String::new(),
        };
        if self.number == 1 && self.kind == "output" {
            extra.push_str(" ndi=\"True\"");
        }
        format!(
            "<output type=\"{}\" number=\"{}\" source=\"{}\"{extra} />",
            self.kind, self.number, self.source
        )
    }
}

pub struct Replay {
    pub recording: bool,
    live: bool,
    channel: &'static str,
    cameras: [u8; 2],
    speeds: [f64; 2],
    /// Số sự kiện đã đánh dấu.
    pub events: usize,
    selected: usize,
    /// Đang phát, và hướng phát.
    pub playing: Option<bool>,
    pub quad: bool,
    /// Khung hình lệch so với hiện tại.
    offset: i64,
    started: Instant,
}

impl Default for Replay {
    fn default() -> Self {
        Self {
            recording: false,
            live: true,
            channel: "A",
            cameras: [1, 2],
            speeds: [1.0, 1.0],
            events: 0,
            selected: 0,
            playing: None,
            quad: false,
            offset: 0,
            started: Instant::now(),
        }
    }
}

impl Replay {
    fn each(&self, wanted: Option<&str>) -> Vec<usize> {
        match wanted.filter(|c| *c != "Current").unwrap_or(self.channel) {
            "A" => vec![0],
            "B" => vec![1],
            _ => vec![0, 1],
        }
    }

    /// `function` đã bỏ chữ `Replay` ở đầu.
    pub fn call(
        &mut self,
        function: &str,
        value: Option<&str>,
        channel: Option<&str>,
    ) -> Result<(), String> {
        let number = || value.and_then(|v| v.parse::<f64>().ok());
        let unknown = || format!("Hàm chưa hỗ trợ: Replay{function}");
        match function {
            "StartRecording" => self.recording = true,
            "StopRecording" => self.recording = false,
            "SelectChannelA" => self.channel = "A",
            "SelectChannelB" => self.channel = "B",
            "SelectChannelAB" => self.channel = "AB",
            "SwapChannels" => {
                self.cameras.swap(0, 1);
                self.speeds.swap(0, 1);
            }
            "Live" => (self.live, self.offset) = (true, 0),
            "Recorded" => self.live = false,
            "JumpToNow" => self.offset = 0,
            "QuadModeOn" => self.quad = true,
            "QuadModeOff" => self.quad = false,
            "SetSpeed" => {
                let speed = number().filter(|v| (0.0..=1.0).contains(v));
                let speed = speed.ok_or("Sai tốc độ")?;
                for index in self.each(channel) {
                    self.speeds[index] = speed;
                }
            }
            "MarkInOut" | "MarkInOutLive" => {
                number().filter(|v| *v > 0.0).ok_or("Sai số giây")?;
                if !self.recording {
                    return Err("Chưa ghi replay".into());
                }
                self.events += 1;
                self.selected = self.events;
            }
            "MarkIn" | "MarkOut" | "MarkCancel" | "UpdateSelectedSpeed" => {}
            "ToggleQuadMode" => self.quad = !self.quad,
            "SelectNextEvent" => self.selected = (self.selected + 1).min(self.events),
            "SelectPreviousEvent" => self.selected = self.selected.saturating_sub(1).max(1),
            "PlaySelectedEvent" | "PlaySelectedEventToOutput" | "PlayLastEventToOutput" => {
                if self.events == 0 {
                    return Err("Chưa có sự kiện".into());
                }
                (self.playing, self.live) = (Some(true), false);
            }
            "StopEvents" | "Pause" => self.playing = None,
            "PlayPause" => self.playing = self.playing.is_none().then_some(true),
            "PlayForward" | "Play" => (self.playing, self.live) = (Some(true), false),
            "PlayBackward" => (self.playing, self.live) = (Some(false), false),
            "FastForward" | "FastBackward" => {
                number()
                    .filter(|v| (1.0..=30.0).contains(v))
                    .ok_or("Sai tốc độ")?;
                (self.playing, self.live) = (Some(function == "FastForward"), false);
            }
            "JumpFrames" => {
                self.offset += number().ok_or("Sai số khung")? as i64;
                self.live = false;
            }
            _ => {
                let (each, camera) = match function.split_once("Camera").ok_or_else(unknown)? {
                    ("A", camera) => (vec![0], camera),
                    ("B", camera) => (vec![1], camera),
                    ("", camera) => (self.each(channel), camera),
                    _ => return Err(unknown()),
                };
                let camera = camera.parse().ok().filter(|n| (1..=16).contains(n));
                let camera = camera.ok_or_else(unknown)?;
                for index in each {
                    self.cameras[index] = camera;
                }
            }
        }
        Ok(())
    }

    pub fn acts(&self) -> [(&'static str, bool); 3] {
        [
            ("ReplayRecording", self.recording),
            ("ReplayLive", self.live),
            ("ReplayQuadMode", self.quad),
        ]
    }

    /// Những gì đẩy qua `ACTS` khi đổi mà không phải bật tắt.
    pub fn marks(&self) -> String {
        format!("{} {:?} {:?}", self.channel, self.cameras, self.speeds)
    }

    pub fn xml(&self) -> String {
        let bool = |b| if b { "True" } else { "False" };
        let [a, b] = self.speeds;
        let clock = |camera: u8| {
            let ms = self.started.elapsed().as_millis() as i64 + self.offset * 40;
            let ms = (ms + i64::from(camera) + 70_200_000).max(0);
            let (seconds, ms) = (ms / 1000, ms % 1000);
            let (h, m, s) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
            format!("2026-12-28T{h:02}:{m:02}:{s:02}.{ms:03}")
        };
        let mut x = format!(
            "<replay live=\"{}\" recording=\"{}\" channelMode=\"{}\" events=\"1\" eventsA=\"1\" \
             eventsB=\"1\" cameraA=\"{}\" cameraB=\"{}\" speed=\"{a}\" speedA=\"{a}\" speedB=\"{b}\">",
            bool(self.live),
            bool(self.recording),
            self.channel,
            self.cameras[0],
            self.cameras[1],
        );
        let (a, b) = (clock(self.cameras[0]), clock(self.cameras[1]));
        let _ = write!(
            x,
            "<timecode>{a}</timecode><timecodeA>{a}</timecodeA><timecodeB>{b}</timecodeB></replay>"
        );
        x
    }
}

/// Một camera PTZ do vMix điều khiển. Số dương là phải, lên, zoom vào, nét xa.
#[derive(Default)]
pub struct Ptz {
    pub pan: f64,
    pub tilt: f64,
    pub zoom: f64,
    pub focus: f64,
    pub place: String,
    /// Đầu quay trong trường quay ảo.
    pub head: stage::Head,
}

impl Ptz {
    pub fn moving(&self) -> bool {
        [self.pan, self.tilt, self.zoom, self.focus] != [0.0; 4]
    }

    /// `None` nếu là hàm lạ.
    pub(crate) fn call(&mut self, function: &str, speed: f64) -> Option<()> {
        match function {
            "ZoomIn" => self.zoom = speed,
            "ZoomOut" => self.zoom = -speed,
            "ZoomStop" => self.zoom = 0.0,
            "FocusFar" => self.focus = speed,
            "FocusNear" => self.focus = -speed,
            "FocusStop" => self.focus = 0.0,
            "FocusAuto" | "FocusManual" => {}
            "Home" => {
                self.place = "Home".into();
                self.head.go_home();
            }
            "MoveStop" => {
                (self.pan, self.tilt) = (0.0, 0.0);
                self.head.drive(0.0, 0.0);
            }
            _ => {
                let way = function.strip_prefix("Move")?;
                let (up, side) = match way.strip_prefix("Up") {
                    Some(side) => (1.0, side),
                    None => match way.strip_prefix("Down") {
                        Some(side) => (-1.0, side),
                        None => (0.0, way),
                    },
                };
                let right = match side {
                    "Right" => 1.0,
                    "Left" => -1.0,
                    "" if up != 0.0 => 0.0,
                    _ => return None,
                };
                (self.pan, self.tilt) = (right * speed, up * speed);
                self.head.drive(self.pan, self.tilt);
            }
        }
        Some(())
    }
}
