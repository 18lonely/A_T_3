//! Trạng thái show giả lập. Cố ý không dùng chung kiểu với crate `vmix`,
//! để lỗi đọc dữ liệu không bị che bởi mã giống nhau ở hai đầu.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    time::Instant,
};

use crate::console::{Fader, Output, Ptz, Replay, amplitude, outputs};

pub struct SimInput {
    pub key: String,
    pub kind: &'static str,
    pub title: String,
    pub duration_ms: u64,
    pub running: bool,
    /// Vị trí phát lúc `since`.
    position_ms: u64,
    since: Instant,
    /// `None` khi input không có tiếng.
    pub muted: Option<bool>,
    pub fader: Fader,
    pub looping: bool,
    pub buses: BTreeSet<char>,
    /// Đường dẫn và thời lượng từng mục của Video List.
    pub items: Vec<(String, u64)>,
    /// Mục đang chọn, tính từ 0.
    pub selected: usize,
    /// Input ảo của một camera PTZ: khóa của camera và vị trí đã lưu.
    pub virtual_of: Option<(String, String)>,
    /// Các trường của title: loại thẻ, tên, giá trị.
    pub fields: Vec<(&'static str, String, String)>,
}

impl SimInput {
    /// Vị trí phát lúc này. Input không có độ dài thì luôn ở 0.
    pub fn position(&self) -> u64 {
        if !self.running || self.duration_ms == 0 {
            return self.position_ms;
        }
        let at = self.position_ms + self.since.elapsed().as_millis() as u64;
        match self.looping {
            true => at % self.duration_ms,
            false => at.min(self.duration_ms),
        }
    }

    /// Mức fader sẽ tới khi hết fade.
    pub fn volume(&self) -> u8 {
        self.fader.target()
    }

    /// Dời tới một vị trí. Đang chạy thì chạy tiếp từ đó.
    pub fn seek(&mut self, position_ms: u64) {
        self.position_ms = position_ms;
        self.since = Instant::now();
    }

    fn run(&mut self, on: bool) {
        // Phát lại một clip đã hết thì bắt đầu từ đầu.
        let ended = self.duration_ms > 0 && self.position() == self.duration_ms;
        self.seek(if on && ended { 0 } else { self.position() });
        self.running = on;
    }

    /// Chọn một mục của Video List. Thời lượng của input là của mục đang chọn.
    fn select(&mut self, index: usize) -> Result<(), String> {
        if self.items.is_empty() {
            // Loại khác có danh sách riêng, giả lập không theo dõi.
            return Ok(());
        }
        let (_, duration) = self.items.get(index).ok_or("Không có mục này")?;
        self.duration_ms = *duration;
        self.selected = index;
        self.seek(0);
        Ok(())
    }

    fn set_loop(&mut self, on: bool) {
        self.seek(self.position());
        self.looping = on;
    }

    fn ended(&self) -> bool {
        self.running && self.duration_ms > 0 && self.position() == self.duration_ms
    }
}

/// Các tham số ít dùng của một lệnh.
#[derive(Clone, Copy, Default)]
pub struct Extra<'a> {
    pub mix: Option<&'a str>,
    pub channel: Option<&'a str>,
    /// `SelectedName`.
    pub name: Option<&'a str>,
}

pub struct Show {
    /// Số input là vị trí trong danh sách, tính từ 1.
    pub inputs: Vec<SimInput>,
    program: usize,
    preview: usize,
    overlays: [usize; 8],
    flags: BTreeMap<&'static str, bool>,
    /// Master là `M`. Bus chưa gán thiết bị thì không có mặt.
    pub buses: BTreeMap<char, (Fader, bool)>,
    pub streams: [bool; 3],
    pub outputs: Vec<Output>,
    pub replay: Replay,
    /// Camera PTZ, theo khóa của input đang điều khiển.
    pub ptz: BTreeMap<String, Ptz>,
    /// Những người trong trường quay ảo.
    pub people: Vec<stage::Person>,
    /// Đang fade thì bỏ qua `SetVolume`, như vMix 30.0.0.44 thật.
    pub stubborn_fades: bool,
    /// Nhận lệnh ghi mà không ghi, như vMix mới cài còn chờ người bấm OK ở *Recording Setup*.
    pub needs_setup: bool,
    started: Instant,
    /// Có tự nhận là giả lập hay không. Tắt đi để đóng vai vMix thật.
    pub marked: bool,
    pub version: String,
}

/// Mục đầu dài đúng bằng thời lượng ghi trong show mẫu.
const ADVERTS: [(&str, u64); 5] = [
    ("D:\\Quảng cáo\\TVC Ngân hàng số.mp4", 90_000),
    ("D:\\Quảng cáo\\TVC Xe điện.mp4", 30_000),
    ("D:\\Quảng cáo\\TVC Nước giải khát.mp4", 15_000),
    ("D:\\Quảng cáo\\Trailer phim cuối tuần.mp4", 45_480),
    ("D:\\Quảng cáo\\Thông báo lịch phát sóng.mov", 20_000),
];

type Fields = &'static [(&'static str, &'static str)];

/// Số input và các trường của ba title mẫu.
const TITLES: [(usize, Fields); 3] = [
    (
        14,
        &[("text", "Headline.Text"), ("text", "Description.Text")],
    ),
    (
        15,
        &[
            ("text", "HomeName.Text"),
            ("text", "AwayName.Text"),
            ("text", "HomeScore.Text"),
            ("text", "AwayScore.Text"),
            ("text", "HomeSets.Text"),
            ("text", "AwaySets.Text"),
            ("text", "Clock.Text"),
            ("text", "Period.Text"),
            ("image", "HomeLogo.Source"),
            ("image", "AwayLogo.Source"),
            ("color", "HomeColor.Fill.Color"),
            ("color", "AwayColor.Fill.Color"),
        ],
    ),
    (16, &[("text", "Message.Text")]),
];

const FLAGS: [(&str, &str); 5] = [
    ("Recording", "recording"),
    ("External", "external"),
    ("MultiCorder", "multiCorder"),
    ("Fullscreen", "fullscreen"),
    ("FadeToBlack", "fadeToBlack"),
];

impl Show {
    /// Show mẫu tiếng Việt. Thêm input đánh số cho đủ `count` nếu lớn hơn show mẫu.
    pub fn demo(count: usize) -> Self {
        let base: [(&'static str, &str, u64, Option<bool>); 22] = [
            ("Capture", "Cam 1 · Toàn cảnh", 0, Some(false)),
            ("Capture", "Cam 2 · Dẫn chương trình", 0, Some(false)),
            ("Capture", "Cam 3 · Khách mời", 0, Some(true)),
            ("NDI", "NDI · Máy trình chiếu", 0, Some(true)),
            ("VideoCall", "Phóng viên tại Đà Nẵng", 0, Some(true)),
            ("Video", "Hình hiệu mở đầu.mp4", 12_480, Some(false)),
            ("Video", "Phóng sự · Bóng đá trẻ.mp4", 184_000, Some(false)),
            ("VideoList", "Quảng cáo giữa giờ", 90_000, Some(false)),
            ("Video", "Nền chuyển động.mov", 30_000, None),
            ("Replay", "Replay", 0, Some(true)),
            ("Image", "Logo chương trình.png", 0, None),
            ("Photos", "Ảnh hậu trường", 0, None),
            ("PowerPoint", "Kịch bản tọa đàm.pptx", 0, None),
            ("GT", "Bảng tên · Khách mời", 0, None),
            ("GT", "Bảng tỷ số", 0, None),
            ("Xaml", "Tin chạy chân trang", 0, None),
            ("Browser", "Đồ họa bình chọn", 0, Some(true)),
            ("Audio", "Micro dẫn chương trình", 0, Some(false)),
            ("Audio", "Micro khách mời", 0, Some(true)),
            ("AudioFile", "Nhạc nền.wav", 215_000, Some(false)),
            ("Colour", "Black", 0, None),
            ("VirtualSet", "Trường quay ảo", 0, None),
        ];
        let mut inputs: Vec<_> = base
            .into_iter()
            .map(|(kind, title, duration_ms, muted)| (kind, title.to_owned(), duration_ms, muted))
            .collect();
        for n in inputs.len() + 1..=count {
            inputs.push((
                "Video",
                format!("Clip {n:03}.mp4"),
                n as u64 * 1000,
                Some(false),
            ));
        }
        let mut show = Self {
            inputs: Vec::new(),
            program: 1,
            preview: 2,
            overlays: [0; 8],
            marked: true,
            version: "29.0.0.48".into(),
            flags: FLAGS.iter().map(|(name, _)| (*name, false)).collect(),
            buses: ['M', 'A', 'B']
                .map(|bus| (bus, (Fader::new(100), false)))
                .into(),
            streams: [false; 3],
            outputs: outputs(),
            replay: Replay::default(),
            ptz: BTreeMap::new(),
            people: vec![stage::Person::new(0.0, 0.0)],
            stubborn_fades: true,
            needs_setup: false,
            started: Instant::now(),
        };
        for (kind, title, duration_ms, muted) in inputs {
            show.add(kind, title, duration_ms, muted);
        }
        for camera in &mut show.inputs[..5] {
            camera.running = true;
        }
        show.overlays[0] = 11;
        for (number, fields) in TITLES {
            let fields = fields
                .iter()
                .map(|(kind, name)| (*kind, (*name).to_owned(), String::new()));
            show.inputs[number - 1].fields = fields.collect();
        }
        show.inputs[7].items = ADVERTS
            .map(|(path, duration)| (path.to_owned(), duration))
            .into();
        show
    }

    pub fn add(
        &mut self,
        kind: &'static str,
        title: String,
        duration_ms: u64,
        muted: Option<bool>,
    ) {
        let n = self.inputs.len() + 1;
        self.inputs.push(SimInput {
            key: format!("5e1f0000-0000-4000-8000-{n:012x}"),
            kind,
            title,
            duration_ms,
            running: false,
            position_ms: 0,
            since: Instant::now(),
            muted,
            fader: Fader::new(100),
            looping: false,
            buses: muted.map(|_| 'M').into_iter().collect(),
            items: Vec::new(),
            selected: 0,
            virtual_of: None,
            fields: Vec::new(),
        });
    }

    /// Gọi một hàm vMix. Chỉ hỗ trợ các hàm làm đổi những gì app đang hiển thị.
    pub fn call(
        &mut self,
        function: &str,
        input: Option<&str>,
        value: Option<&str>,
        extra: Extra,
    ) -> Result<(), String> {
        if let Some(function) = function.strip_prefix("Replay") {
            return self.replay.call(function, value, extra.channel);
        }
        let target = input.map(|i| self.resolve(i)).transpose()?;
        let or_preview = target.unwrap_or(self.preview);
        match function {
            "Cut" | "Fade" | "Merge" | "Wipe" | "Zoom" | "CrossZoom" | "Slide" | "Fly" | "Cube"
            | "Stinger1" | "Stinger2" => {
                if or_preview != self.program {
                    self.preview = std::mem::replace(&mut self.program, or_preview);
                }
            }
            // Bốn nút chuyển cảnh trên cửa sổ vMix.
            "Transition1" | "Transition2" | "Transition3" | "Transition4" => {
                std::mem::swap(&mut self.program, &mut self.preview);
            }
            "Stinger3" | "Stinger4" => {
                self.preview = std::mem::replace(&mut self.program, or_preview);
            }
            "QuickPlay" => {
                self.program = or_preview;
                self.inputs[or_preview - 1].run(true);
            }
            "CutDirect" | "ActiveInput" => self.program = or_preview,
            "PreviewInput" => self.preview = or_preview,
            "Play" => self.inputs[or_preview - 1].run(true),
            "Pause" => self.inputs[or_preview - 1].run(false),
            "PlayPause" => {
                let input = &mut self.inputs[or_preview - 1];
                input.run(!input.running);
            }
            "Restart" => self.inputs[or_preview - 1].seek(0),
            "Loop" => {
                let input = &mut self.inputs[or_preview - 1];
                input.set_loop(!input.looping);
            }
            "LoopOn" => self.inputs[or_preview - 1].set_loop(true),
            "LoopOff" => self.inputs[or_preview - 1].set_loop(false),
            "AudioBusOn" | "AudioBusOff" => {
                let input = &mut self.inputs[or_preview - 1];
                input.muted.ok_or("Input không có tiếng")?;
                let bus = value.and_then(|v| v.parse().ok());
                let bus = bus.filter(|b| ('A'..='G').contains(b) || *b == 'M');
                let bus: char = bus.ok_or("Sai bus")?;
                match function {
                    "AudioBusOn" => input.buses.insert(bus),
                    _ => input.buses.remove(&bus),
                };
            }
            "SelectIndex" => {
                let number = value.and_then(|v| v.parse::<usize>().ok());
                let index = number.and_then(|n| n.checked_sub(1)).ok_or("Sai số mục")?;
                self.inputs[or_preview - 1].select(index)?;
            }
            "NextItem" | "PreviousItem" => {
                let input = &mut self.inputs[or_preview - 1];
                let next = match function {
                    "NextItem" => input.selected + 1,
                    _ => input.selected.saturating_sub(1),
                };
                input.select(next.min(input.items.len().saturating_sub(1)))?;
            }
            "SetText" => self.set_field(or_preview, "text", extra.name, value)?,
            "SetImage" => self.set_field(or_preview, "image", extra.name, value)?,
            "SetColor" => self.set_field(or_preview, "color", extra.name, value)?,
            "SetVolume" | "SetVolumeFade" => {
                let input = &mut self.inputs[or_preview - 1];
                input.muted.ok_or("Input không có tiếng")?;
                input.fader.set(value, self.stubborn_fades)?;
            }
            "SetMasterVolume" | "SetMasterVolumeFade" => self.set_bus('M', value)?,
            "MasterAudioOn" => self.mute_bus('M', false)?,
            "MasterAudioOff" => self.mute_bus('M', true)?,
            "StartStreaming" | "StopStreaming" => {
                let on = function == "StartStreaming";
                match value.filter(|v| !v.is_empty()) {
                    None => self.streams = [on; 3],
                    // vMix đánh số luồng từ 0.
                    Some(index) => {
                        let stream = index
                            .parse()
                            .ok()
                            .and_then(|i: usize| self.streams.get_mut(i));
                        *stream.ok_or("Sai số luồng")? = on;
                    }
                }
            }
            "Fullscreen" => self.toggle("Fullscreen"),
            "FullscreenOn" => self.set_flag("Fullscreen", true)?,
            "FullscreenOff" => self.set_flag("Fullscreen", false)?,
            "AudioOn" => self.set_muted(or_preview, false)?,
            "AudioOff" => self.set_muted(or_preview, true)?,
            "SelectCategory" => return Ok(()),
            "OverlayInputAllOff" => self.overlays = [0; 8],
            "FadeToBlack" => self.toggle("FadeToBlack"),
            "StartStopRecording" => self.toggle("Recording"),
            "StartStopStreaming" => self.streams = [!self.streams.contains(&true); 3],
            _ if function.starts_with("PTZ") => {
                let camera = target.ok_or("Thiếu input")? - 1;
                self.move_camera(&function[3..], camera, value)?;
            }
            _ => {
                let bus = function.strip_prefix("SetBus").and_then(|rest| {
                    let (bus, rest) = rest.split_at_checked(1)?;
                    matches!(rest, "Volume" | "VolumeFade").then(|| bus.parse().ok())?
                });
                if let Some(bus) = bus {
                    self.set_bus(bus, value)?;
                } else if function.starts_with("SetOutput") {
                    self.set_output(&function[3..], target, value, extra.mix)?;
                } else if let Some(name) = function.strip_prefix("Start") {
                    self.set_flag(name, true)?;
                } else if let Some(name) = function.strip_prefix("Stop") {
                    self.set_flag(name, false)?;
                } else {
                    self.overlay(function, or_preview)?;
                }
            }
        }
        Ok(())
    }

    /// `function` đã bỏ chữ `PTZ` ở đầu. `camera` là vị trí của input trong danh sách.
    fn move_camera(
        &mut self,
        function: &str,
        camera: usize,
        value: Option<&str>,
    ) -> Result<(), String> {
        let key = self.inputs[camera].key.clone();
        let speed = value.map_or(Ok(0.5), str::parse::<f64>);
        let speed = speed.ok().filter(|v| (0.0..=1.0).contains(v));
        let speed = speed.ok_or("Sai tốc độ")?;
        match function {
            "CreateVirtualInput" => {
                let place = self.ptz.entry(key.clone()).or_default().place.clone();
                let title = format!("{} · {place}", self.inputs[camera].title);
                // Tài liệu vMix không nêu tên loại của input ảo trong XML, ở đây tạm đặt.
                self.add("Virtual", title, 0, None);
                let made = self.inputs.last_mut().expect("vừa thêm");
                made.virtual_of = Some((key, place));
                return Ok(());
            }
            "UpdateVirtualInput" | "MoveToVirtualInputPosition" => {
                let kept = self.inputs[camera].virtual_of.clone();
                let (owner, place) = kept.ok_or("Không phải input ảo")?;
                let ptz = self.ptz.entry(owner.clone()).or_default();
                match function {
                    "UpdateVirtualInput" => {
                        let place = ptz.place.clone();
                        self.inputs[camera].virtual_of = Some((owner, place));
                    }
                    _ => ptz.place = place,
                }
                return Ok(());
            }
            _ => {}
        }
        self.ptz
            .entry(key)
            .or_default()
            .call(function, speed)
            .ok_or_else(|| format!("Hàm chưa hỗ trợ: PTZ{function}"))
    }

    /// Không nêu tên thì vMix lấy trường đầu tiên. Input không có trường nào thì bỏ qua, vì show
    /// mẫu không khai trường cho mọi title.
    fn set_field(
        &mut self,
        number: usize,
        kind: &str,
        name: Option<&str>,
        value: Option<&str>,
    ) -> Result<(), String> {
        let fields = &mut self.inputs[number - 1].fields;
        if fields.is_empty() {
            return Ok(());
        }
        let mut same_kind = fields.iter_mut().filter(|(k, ..)| *k == kind);
        let field = same_kind.find(|(_, own, _)| name.is_none_or(|name| own == name));
        field.ok_or("Không có trường này")?.2 = value.unwrap_or_default().to_owned();
        Ok(())
    }

    /// Giá trị một trường của title, để kiểm thử xem khán giả thấy gì.
    pub fn field(&self, number: usize, name: &str) -> Option<&str> {
        let mut fields = self.inputs.get(number.checked_sub(1)?)?.fields.iter();
        fields
            .find(|(_, own, _)| own == name)
            .map(|(.., value)| value.as_str())
    }

    fn set_bus(&mut self, bus: char, value: Option<&str>) -> Result<(), String> {
        let stubborn = self.stubborn_fades;
        let (fader, _) = self.buses.get_mut(&bus).ok_or("Bus chưa gán thiết bị")?;
        fader.set(value, stubborn)
    }

    fn mute_bus(&mut self, bus: char, muted: bool) -> Result<(), String> {
        self.buses.get_mut(&bus).ok_or("Bus chưa gán thiết bị")?.1 = muted;
        Ok(())
    }

    fn set_output(
        &mut self,
        name: &str,
        input: Option<usize>,
        source: Option<&str>,
        mix: Option<&str>,
    ) -> Result<(), String> {
        // vMix 30 đổi chính Output 2 khi nhận lệnh cho External 2.
        let name = match name {
            "OutputExternal2" => "Output2",
            name => name,
        };
        let output = self.outputs.iter_mut().find(|o| o.name == name);
        let output = output.ok_or("Không có đầu ra này")?;
        let source = source.unwrap_or_default();
        let (input, mix) = match source {
            "Output" | "Preview" | "MultiView" | "Replay" => (0, 0),
            "Input" => (input.ok_or("Thiếu input")?, 0),
            "Mix" => (0, mix.and_then(|m| m.parse().ok()).ok_or("Thiếu Mix")?),
            _ => return Err(format!("Nguồn lạ: {source}")),
        };
        (output.source, output.input, output.mix) = (source.into(), input, mix);
        Ok(())
    }

    /// Các mức vừa đổi, dạng dòng `ACTS`. Đang fade thì đổi liên tục.
    pub(crate) fn moved(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        for (index, input) in self.inputs.iter_mut().enumerate() {
            if let Some(level) = input.fader.moved() {
                lines.push(format!("ACTS OK InputVolume {} {level}", index + 1));
            }
        }
        for (bus, (fader, _)) in &mut self.buses {
            if let Some(level) = fader.moved() {
                let name = match bus {
                    'M' => "MasterVolume".to_owned(),
                    bus => format!("Bus{bus}Volume"),
                };
                lines.push(format!("ACTS OK {name} {level}"));
            }
        }
        lines
    }

    /// Dừng các clip vừa chạy hết.
    pub fn stop_ended(&mut self) -> bool {
        let mut any = false;
        for input in self.inputs.iter_mut().filter(|i| i.ended()) {
            input.run(false);
            any = true;
        }
        any
    }

    pub(crate) fn any_ended(&self) -> bool {
        self.inputs.iter().any(SimInput::ended)
    }

    fn overlay(&mut self, function: &str, target: usize) -> Result<(), String> {
        let unknown = || format!("Hàm chưa hỗ trợ: {function}");
        let rest = function.strip_prefix("OverlayInput").ok_or_else(unknown)?;
        let channel: usize = rest
            .get(..1)
            .and_then(|c| c.parse().ok())
            .ok_or_else(unknown)?;
        if !(1..=8).contains(&channel) {
            return Err(unknown());
        }
        let slot = &mut self.overlays[channel - 1];
        *slot = match &rest[1..] {
            "In" => target,
            "Out" | "Off" => 0,
            "" if *slot == target => 0,
            "" => target,
            _ => return Err(unknown()),
        };
        Ok(())
    }

    /// Input có thể là số (0 = Preview, -1 = Program), GUID hoặc tên.
    pub(crate) fn resolve(&self, input: &str) -> Result<usize, String> {
        match input {
            "0" => return Ok(self.preview),
            "-1" => return Ok(self.program),
            _ => {}
        }
        let index = match input.parse::<usize>() {
            Ok(n) => Some(n - 1).filter(|i| *i < self.inputs.len()),
            Err(_) => self
                .inputs
                .iter()
                .position(|i| i.key == input || i.title == input),
        };
        index
            .map(|i| i + 1)
            .ok_or_else(|| format!("Không có input {input}"))
    }

    fn set_muted(&mut self, number: usize, muted: bool) -> Result<(), String> {
        let slot = &mut self.inputs[number - 1].muted;
        *slot.as_mut().ok_or("Input không có tiếng")? = muted;
        Ok(())
    }

    fn set_flag(&mut self, name: &str, on: bool) -> Result<(), String> {
        if self.needs_setup && on && matches!(name, "Recording" | "MultiCorder") {
            return Ok(());
        }
        *self.flags.get_mut(name).ok_or("Hàm chưa hỗ trợ")? = on;
        Ok(())
    }

    fn toggle(&mut self, name: &str) {
        if let Some(flag) = self.flags.get_mut(name) {
            *flag ^= true;
        }
    }

    pub fn tally(&self) -> String {
        (1..=self.inputs.len())
            .map(|n| {
                if n == self.program || self.overlays.contains(&n) {
                    '1'
                } else if n == self.preview {
                    '2'
                } else {
                    '0'
                }
            })
            .collect()
    }

    /// Mọi giá trị activator hiện tại. So hai ảnh chụp để biết cần đẩy sự kiện nào.
    pub fn acts(&self) -> BTreeMap<String, u8> {
        let mut acts = BTreeMap::new();
        for (index, input) in self.inputs.iter().enumerate() {
            let n = index + 1;
            acts.insert(format!("Input {n}"), u8::from(n == self.program));
            acts.insert(format!("InputPreview {n}"), u8::from(n == self.preview));
            acts.insert(format!("InputPlaying {n}"), u8::from(input.running));
            if let Some(muted) = input.muted {
                acts.insert(format!("InputAudio {n}"), u8::from(!muted));
            }
            for (channel, target) in self.overlays.iter().enumerate() {
                acts.insert(
                    format!("Overlay{} {n}", channel + 1),
                    u8::from(*target == n),
                );
            }
        }
        for (name, on) in &self.flags {
            acts.insert((*name).to_owned(), u8::from(*on));
        }
        // Chỉ báo có luồng nào đó đang phát, không nói luồng nào.
        let live = self.streams.contains(&true);
        acts.insert("Streaming".into(), u8::from(live));
        for (bus, (_, muted)) in &self.buses {
            let name = match bus {
                'M' => "MasterAudio".to_owned(),
                bus => format!("Bus{bus}Audio"),
            };
            acts.insert(name, u8::from(!muted));
        }
        for (name, on) in self.replay.acts() {
            acts.insert(name.into(), u8::from(on));
        }
        acts
    }

    pub fn xml(&self) -> String {
        let bool = |b| if b { "True" } else { "False" };
        let mut x = format!(
            "<vmix><version>{}</version><edition>Pro</edition>",
            self.version
        );
        // vMix thật không có thẻ này. App dựa vào nó để biết có được gửi lệnh hay không.
        if self.marked {
            x.push_str("<simulator>vmix-sim</simulator>");
        }
        x.push_str("<inputs>");
        for (index, i) in self.inputs.iter().enumerate() {
            let title = escape(&i.title);
            let ended = i.duration_ms > 0 && i.position() == i.duration_ms;
            let state = match i.running {
                true => "Running",
                false if ended => "Completed",
                false => "Paused",
            };
            let _ = write!(
                x,
                "<input key=\"{}\" number=\"{}\" type=\"{}\" title=\"{title}\" shortTitle=\"{title}\" \
                 state=\"{state}\" position=\"{}\" duration=\"{}\" loop=\"{}\"",
                i.key,
                index + 1,
                i.kind,
                i.position(),
                i.duration_ms,
                bool(i.looping),
            );
            if let Some(muted) = i.muted {
                let buses: Vec<_> = i.buses.iter().map(char::to_string).collect();
                // Nguồn trực tiếp và nguồn chỉ có tiếng thì luôn có tiếng, video thì khi đang chạy.
                let sounding = !muted && (i.running || i.kind.starts_with("Audio"));
                let _ = write!(
                    x,
                    " muted=\"{}\" volume=\"{}\" balance=\"0\" solo=\"False\" audiobusses=\"{}\" {}",
                    bool(muted),
                    amplitude(i.fader.level()),
                    buses.join(","),
                    i.fader.meters(index, self.started, sounding),
                );
            }
            if i.kind == "Replay" {
                let _ = write!(x, ">{title}{}</input>", self.replay.xml());
                continue;
            }
            if i.items.is_empty() {
                let _ = write!(x, ">{title}");
                for (index, (kind, name, value)) in i.fields.iter().enumerate() {
                    let (name, value) = (escape(name), escape(value));
                    let _ = write!(
                        x,
                        "<{kind} index=\"{index}\" name=\"{name}\">{value}</{kind}>"
                    );
                }
                x.push_str("</input>");
                continue;
            }
            let _ = write!(x, " selectedIndex=\"{}\">{title}<list>", i.selected + 1);
            for (index, (path, _)) in i.items.iter().enumerate() {
                let mark = match index == i.selected {
                    true => " selected=\"true\"",
                    false => "",
                };
                let path = escape(path);
                let _ = write!(x, "<item enabled=\"true\"{mark}>{path}</item>");
            }
            x.push_str("</list></input>");
        }
        x.push_str("</inputs><overlays>");
        for (channel, target) in self.overlays.iter().enumerate() {
            let _ = match target {
                0 => write!(x, "<overlay number=\"{}\"/>", channel + 1),
                n => write!(x, "<overlay number=\"{}\">{n}</overlay>", channel + 1),
            };
        }
        let _ = write!(
            x,
            "</overlays><preview>{}</preview><active>{}</active>",
            self.preview, self.program
        );
        for (name, tag) in FLAGS {
            let _ = write!(x, "<{tag}>{}</{tag}>", bool(self.flags[name]));
        }
        let [one, two, three] = self.streams.map(bool);
        let live = bool(self.streams.contains(&true));
        let _ = write!(
            x,
            "<streaming channel1=\"{one}\" channel2=\"{two}\" channel3=\"{three}\">{live}</streaming><audio>"
        );
        for (bus, (fader, muted)) in &self.buses {
            let tag = match bus {
                'M' => "master".to_owned(),
                bus => format!("bus{bus}"),
            };
            let _ = write!(
                x,
                "<{tag} volume=\"{}\" muted=\"{}\" {}/>",
                amplitude(fader.level()),
                bool(*muted),
                fader.meters(*bus as usize, self.started, !muted),
            );
        }
        x.push_str("</audio><outputs>");
        for output in &self.outputs {
            x.push_str(&output.xml());
        }
        x.push_str("</outputs>");
        x.push_str("</vmix>");
        x
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}
