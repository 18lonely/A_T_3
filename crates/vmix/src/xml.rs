use roxmltree::{Document, Node};

use crate::{
    BusState, Input, InputGroup, Levels, ListItem, OutputState, PlayState, ReplayChannel,
    ReplayState, Tally, TitleField, TitleKind, VmixError, VmixErrorCode, VmixState,
};

fn not_vmix(detail: String) -> VmixError {
    VmixError::new(VmixErrorCode::NotVmix, detail)
}

/// Tiêu đề input có thể chứa ký tự điều khiển mà XML 1.0 không cho phép.
pub(crate) fn clean(xml: &str) -> String {
    xml.chars()
        .filter(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r'))
        .collect()
}

pub(crate) fn document(clean: &str) -> Result<Document<'_>, VmixError> {
    let doc = Document::parse(clean.trim_start_matches('\u{feff}'))
        .map_err(|e| not_vmix(e.to_string()))?;
    if !doc.root_element().has_tag_name("vmix") {
        let name = doc.root_element().tag_name().name();
        return Err(not_vmix(format!("thẻ gốc <{name}>")));
    }
    Ok(doc)
}

pub fn parse_state(xml: &str) -> Result<VmixState, VmixError> {
    let clean = clean(xml);
    let doc = document(&clean)?;
    let root = doc.root_element();

    let mut state = VmixState {
        version: text(root, "version").to_owned(),
        edition: text(root, "edition").to_owned(),
        simulated: child(root, "simulator").is_some(),
        preview: number(text(root, "preview")),
        program: number(text(root, "active")),
        recording: flag(text(root, "recording")),
        streaming: flag(text(root, "streaming")),
        fade_to_black: flag(text(root, "fadeToBlack")),
        external: flag(text(root, "external")),
        multi_corder: flag(text(root, "multiCorder")),
        fullscreen: flag(text(root, "fullscreen")),
        streams: parse_streams(root),
        buses: buses(root)
            .map(|(bus, node)| parse_bus(bus, node))
            .collect(),
        outputs: child(root, "outputs")
            .into_iter()
            .flat_map(|n| n.children())
            .filter_map(parse_output)
            .collect(),
        replay: inputs(root)
            .find_map(|n| child(n, "replay"))
            .map(parse_replay),
        read_at: 0,
        inputs: inputs(root).filter_map(parse_input).collect(),
    };
    // TALLY đánh theo vị trí, nên thứ tự phải theo số input.
    state.inputs.sort_by_key(|i| i.number);
    state.buses.sort_by_key(|b| (b.bus != 'M', b.bus));

    for overlay in child(root, "overlays")
        .into_iter()
        .flat_map(|n| n.children())
        .filter(|n| n.has_tag_name("overlay"))
    {
        let channel = overlay.attribute("number").and_then(|v| v.parse().ok());
        let target = number(overlay.text().unwrap_or_default());
        if let (Some(channel), Some(target)) = (channel, target)
            && let Some(input) = state.inputs.iter_mut().find(|i| i.number == target)
        {
            input.overlays.push(channel);
        }
    }
    state.derive_tally();
    Ok(state)
}

/// Chỉ đọc đồng hồ mức và mã giờ của Replay. Gọi nhiều lần mỗi giây, nên bỏ qua phần còn lại.
pub fn parse_levels(xml: &str) -> Result<Levels, VmixError> {
    let clean = clean(xml);
    let doc = document(&clean)?;
    let root = doc.root_element();
    let inputs_with_sound = inputs(root).filter_map(|node| {
        let level = meter(node);
        (level != [0, 0]).then_some((node.attribute("key")?.to_owned(), level))
    });
    let replay = inputs(root).find_map(|n| child(n, "replay"));
    let time = |name| replay.map_or("", |node| text(node, name)).to_owned();
    Ok(Levels {
        buses: buses(root).map(|(bus, node)| (bus, meter(node))).collect(),
        inputs: inputs_with_sound.collect(),
        time_a: time("timecodeA"),
        time_b: time("timecodeB"),
    })
}

fn inputs<'a, 'i>(root: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    let list = child(root, "inputs").into_iter();
    list.flat_map(|n| n.children())
        .filter(|n| n.has_tag_name("input"))
}

/// `<audio>` có một thẻ `master` và các thẻ `busA` đến `busG`.
fn buses<'a, 'i>(root: Node<'a, 'i>) -> impl Iterator<Item = (char, Node<'a, 'i>)> {
    let list = child(root, "audio").into_iter().flat_map(|n| n.children());
    list.filter_map(|node| match node.tag_name().name() {
        "master" => Some(('M', node)),
        name => {
            let bus = name.strip_prefix("bus")?.parse().ok()?;
            ('A'..='G').contains(&bus).then_some((bus, node))
        }
    })
}

fn parse_bus(bus: char, node: Node) -> BusState {
    BusState {
        bus,
        volume: fader(node.attribute("volume")).unwrap_or(0),
        muted: node.attribute("muted").is_some_and(flag),
    }
}

/// `volume` trong XML là biên độ 0–100, còn `SetVolume` nhận vị trí fader 0–100. Theo nhân viên
/// vMix (diễn đàn, chủ đề 8833): biên độ = (vị trí / 100)^4. Đọc nhầm thang thì fader ở 50
/// hiện thành 6.
fn fader(amplitude: Option<&str>) -> Option<u8> {
    let amplitude: f64 = decimal(amplitude?)?;
    Some(((amplitude / 100.0).clamp(0.0, 1.0).powf(0.25) * 100.0).round() as u8)
}

/// Máy Windows tiếng Việt có thể ghi số thực với dấu phẩy.
fn decimal(value: &str) -> Option<f64> {
    let value: f64 = value.trim().replace(',', ".").parse().ok()?;
    value.is_finite().then_some(value)
}

/// Mức hai kênh trái, phải, đưa về cùng thang với fader và tính bằng phần nghìn.
fn meter(node: Node) -> [u16; 2] {
    ["meterF1", "meterF2"].map(|name| {
        let level = node.attribute(name).and_then(decimal).unwrap_or(0.0);
        (level.clamp(0.0, 1.0).powf(0.25) * 1000.0).round() as u16
    })
}

/// `<streaming channel1="True" channel2="False">True</streaming>`.
fn parse_streams(root: Node) -> Vec<bool> {
    let node = child(root, "streaming");
    let channel = |n: u8| node?.attribute(format!("channel{n}").as_str()).map(flag);
    (1..=5).map_while(channel).collect()
}

fn parse_output(node: Node) -> Option<OutputState> {
    if !node.has_tag_name("output") {
        return None;
    }
    let attr = |name| node.attribute(name).unwrap_or_default();
    let on = |name| node.attribute(name).is_some_and(flag);
    Some(OutputState {
        kind: attr("type").to_ascii_lowercase(),
        number: attr("number").parse().unwrap_or(1),
        source: attr("source").to_owned(),
        mix: attr("mix").parse().ok(),
        input: number(attr("inputNumber")),
        ndi: on("ndi"),
        omt: on("omt"),
        srt: on("srt"),
    })
}

fn parse_replay(node: Node) -> ReplayState {
    let on = |name| node.attribute(name).is_some_and(flag);
    let count = |name| node.attribute(name).and_then(|v| v.parse().ok());
    let speed = |name| {
        let speed = node.attribute(name).and_then(decimal).unwrap_or(1.0);
        (speed.clamp(0.0, 1.0) * 100.0).round() as u8
    };
    ReplayState {
        recording: on("recording"),
        live: on("live"),
        channel: match node.attribute("channelMode") {
            Some("AB") => ReplayChannel::Both,
            Some("B") => ReplayChannel::B,
            _ => ReplayChannel::A,
        },
        events_a: count("eventsA").unwrap_or(1),
        events_b: count("eventsB").unwrap_or(1),
        camera_a: count("cameraA").unwrap_or(1),
        camera_b: count("cameraB").unwrap_or(1),
        speed_a: speed("speedA"),
        speed_b: speed("speedB"),
        quad: None,
    }
}

fn parse_input(node: Node) -> Option<Input> {
    let attr = |name| node.attribute(name).unwrap_or_default();
    let kind = attr("type").to_owned();
    let key = node.attribute("key")?;
    let (items, selected) = parse_list(node, key);
    Some(Input {
        key: key.to_owned(),
        number: node.attribute("number")?.parse().ok()?,
        group: InputGroup::from_kind(&kind),
        kind,
        title: attr("title").to_owned(),
        state: match attr("state") {
            "Running" => PlayState::Running,
            "Completed" => PlayState::Completed,
            _ => PlayState::Paused,
        },
        duration_ms: attr("duration").parse().unwrap_or(0),
        position_ms: attr("position").parse().unwrap_or(0),
        looping: flag(attr("loop")),
        muted: node.attribute("muted").map(flag),
        volume: node
            .attribute("muted")
            .and_then(|_| fader(node.attribute("volume")).or(Some(100))),
        tally: Tally::Off,
        overlays: Vec::new(),
        items,
        selected,
        fields: parse_fields(node),
    })
}

/// `<text index="0" name="Headline.Text">`, `<image … name="Logo.Source">`. Thẻ `<color>` của title GT
/// không thấy trong tài liệu, nên không có thì người dùng tự gõ tên trường.
fn parse_fields(input: Node) -> Vec<TitleField> {
    let fields = input.children().filter_map(|node| {
        let kind = match node.tag_name().name() {
            "text" => TitleKind::Text,
            "image" => TitleKind::Image,
            "color" => TitleKind::Color,
            _ => return None,
        };
        let name = node.attribute("name").filter(|name| !name.is_empty())?;
        Some(TitleField {
            name: name.to_owned(),
            kind,
        })
    });
    fields.collect()
}

/// `<list><item enabled="true" selected="true">đường dẫn</item>…</list>`.
fn parse_list(input: Node, key: &str) -> (Vec<ListItem>, Option<u32>) {
    let nodes: Vec<_> = child(input, "list")
        .into_iter()
        .flat_map(|list| list.children())
        .filter(|n| n.has_tag_name("item"))
        .collect();
    let marked = nodes
        .iter()
        .position(|n| n.attribute("selected").is_some_and(flag));
    let selected = marked
        .and_then(|index| u32::try_from(index + 1).ok())
        .or_else(|| number(input.attribute("selectedIndex")?))
        .filter(|n| *n as usize <= nodes.len());
    let items = nodes
        .iter()
        .map(|n| {
            let enabled = n.attribute("enabled").is_none_or(flag);
            ListItem::new(key, n.text().unwrap_or_default().trim(), enabled)
        })
        .collect();
    (items, selected)
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|n| n.has_tag_name(name))
}

fn text<'a>(node: Node<'a, '_>, name: &str) -> &'a str {
    child(node, name)
        .and_then(|n| n.text())
        .unwrap_or_default()
        .trim()
}

fn flag(value: &str) -> bool {
    value.eq_ignore_ascii_case("true")
}

/// vMix dùng 0 khi không có input nào.
fn number(value: &str) -> Option<u32> {
    value.trim().parse().ok().filter(|n| *n > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Theo ví dụ trong tài liệu HTTP Web API của vMix, thêm tiếng Việt và ký tự điều khiển.
    const SAMPLE: &str = "<vmix><version>29.0.0.48</version><edition>4K</edition><inputs>\
        <input key=\"b\" number=\"2\" type=\"VideoList\" title=\"Phóng sự &amp; tin\u{1}\" state=\"Running\" position=\"1500\" duration=\"61500\" loop=\"False\" muted=\"True\">x</input>\
        <input key=\"a\" number=\"1\" type=\"Capture\" title=\"Cam 1\" state=\"Running\" duration=\"0\" muted=\"False\"/>\
        <input key=\"c\" number=\"3\" type=\"GT\" title=\"Bảng tên\" state=\"Paused\" duration=\"0\"><text index=\"0\" name=\"Tên.Text\">An &amp; Bình</text><image index=\"0\" name=\"Logo.Source\"/><overlay index=\"0\" key=\"a\"/></input>\
        <input key=\"d\" number=\"4\" type=\"Unknown9\" title=\"\" state=\"Completed\" duration=\"x\"/>\
        <input number=\"5\"/></inputs>\
        <overlays><overlay number=\"1\"/><overlay number=\"2\">3</overlay></overlays>\
        <preview>2</preview><active>1</active><fadeToBlack>False</fadeToBlack>\
        <recording duration=\"5\">True</recording><streaming>False</streaming></vmix>";

    #[test]
    fn reads_inputs_overlays_and_flags() {
        let s = parse_state(SAMPLE).unwrap();
        assert_eq!(
            (s.version.as_str(), s.edition.as_str()),
            ("29.0.0.48", "4K")
        );
        assert_eq!((s.program, s.preview), (Some(1), Some(2)));
        let fields: Vec<_> = s.inputs[2]
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.kind))
            .collect();
        assert_eq!(
            fields,
            [
                ("Tên.Text", TitleKind::Text),
                ("Logo.Source", TitleKind::Image)
            ]
        );
        assert!(s.recording && !s.streaming && !s.fade_to_black);
        let keys: Vec<_> = s.inputs.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(
            keys,
            ["a", "b", "c", "d"],
            "sắp theo số, bỏ input thiếu key"
        );
        assert_eq!(s.inputs[1].title, "Phóng sự & tin");
        let list = &s.inputs[1];
        assert_eq!((list.duration_ms, list.position_ms), (61_500, 1500));
        assert_eq!(s.inputs[2].overlays, [2]);
        assert_eq!((s.inputs[0].muted, s.inputs[2].muted), (Some(false), None));
        assert_eq!(s.inputs[3].group, InputGroup::Other);
        let tally: Vec<_> = s.inputs.iter().map(|i| i.tally).collect();
        use Tally::*;
        assert_eq!(tally, [Program, Preview, Program, Off]);
    }

    #[test]
    fn reads_the_items_of_a_video_list() {
        let list = |extra: &str, items: &str| {
            let xml = format!(
                "<vmix><inputs><input key=\"k-1\" number=\"1\" type=\"VideoList\" title=\"QC\" \
                 duration=\"15000\"{extra}>QC<list>{items}</list></input></inputs></vmix>"
            );
            parse_state(&xml).unwrap().inputs.remove(0)
        };
        let input = list(
            "",
            "<item enabled=\"true\">D:\\QC\\Sữa &amp; bánh.mp4</item>\
             <item enabled=\"False\" selected=\"true\">/mnt/b.mov</item><item/>",
        );
        let names: Vec<_> = input.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["Sữa & bánh.mp4", "b.mov", ""]);
        assert_eq!(input.selected, Some(2));
        assert!(input.items[0].enabled && !input.items[1].enabled);
        assert!(input.items.iter().all(|i| i.duration_ms.is_none()));

        // Đổi thứ tự thì khóa đi theo file.
        let swapped = list(
            " selectedIndex=\"1\"",
            "<item>/mnt/b.mov</item><item>D:\\QC\\Sữa &amp; bánh.mp4</item>",
        );
        assert_eq!(swapped.selected, Some(1));
        assert_eq!(swapped.items[0].key, input.items[1].key);
        assert_eq!(swapped.items[1].key, input.items[0].key);
        assert_ne!(swapped.items[0].key, swapped.items[1].key);
        let beyond = list(" selectedIndex=\"9\"", "<item>a</item>");
        assert_eq!(beyond.selected, None);
        let plain = parse_state(SAMPLE).unwrap();
        assert!(plain.inputs.iter().all(|i| i.items.is_empty()));
    }

    /// Lấy từ vMix 30.0.0.44 bản Trial ngày 30/12/2026, chỉ đổi thư mục của file.
    const REAL: &str = include_str!("../tests/data/vmix-30.0.0.44.xml");

    #[test]
    fn reads_a_real_vmix_30() {
        let s = parse_state(REAL).unwrap();
        assert_eq!(
            (s.version.as_str(), s.edition.as_str(), s.simulated),
            ("30.0.0.44", "Trial", false)
        );
        let kinds: Vec<_> = s.inputs.iter().map(|i| i.kind.as_str()).collect();
        assert_eq!(
            kinds,
            [
                "Video",
                "Video",
                "VideoList",
                "Image",
                "Image",
                "Colour",
                "GT",
                "Xaml"
            ]
        );
        let list = &s.inputs[2];
        let names: Vec<_> = list.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["clip-A.mp4", "clip-B.mp4", "clip-C.mp4"]);
        assert_eq!((list.selected, list.volume), (Some(1), Some(100)));
        assert_eq!(s.inputs[3].volume, None, "ảnh không có tiếng");
        let fields = |index: usize| s.inputs[index].fields.iter().map(|f| f.name.as_str());
        assert!(fields(6).any(|name| name == "Home Score.Text"));
        assert!(fields(7).eq(["Headline", "Description"]));
        let kinds: Vec<_> = s
            .outputs
            .iter()
            .map(|o| (o.kind.as_str(), o.number))
            .collect();
        assert_eq!(kinds[..2], [("fullscreen", 1), ("fullscreen", 2)]);
        assert_eq!(kinds.len(), 10, "không có External riêng");
        assert_eq!(s.buses.len(), 1, "chỉ có Master khi chưa gán bus");
        assert!(!s.recording, "thẻ recording có thêm thuộc tính filename1");
        let hidden = crate::redact_state(REAL).unwrap();
        assert!(!hidden.contains("Show") && !hidden.contains("clip-A"));
        assert_eq!(parse_state(&hidden).unwrap().inputs.len(), 8);
    }

    #[test]
    fn rejects_other_servers() {
        for body in ["", "<html></html>", "Not found", "<vmix>"] {
            let error = parse_state(body).unwrap_err();
            assert_eq!(error.code, VmixErrorCode::NotVmix, "{body}");
        }
    }

    #[test]
    fn moves_running_clips_forward() {
        let mut s = parse_state(SAMPLE).unwrap();
        s.stamp(10_000);
        assert_eq!(s.read_at, 10_000);
        s.advance(12_000);
        assert_eq!(s.inputs[1].position_ms, 3500);
        assert_eq!(s.inputs[0].position_ms, 0, "camera không có vị trí phát");
        s.stamp(12_000);
        s.advance(500_000);
        assert_eq!(s.inputs[1].position_ms, 61_500, "không vượt quá cuối clip");
        s.inputs[1].looping = true;
        s.inputs[1].position_ms = 60_000;
        s.advance(14_000);
        assert_eq!(s.inputs[1].position_ms, 500, "clip lặp quay về đầu");
        s.inputs[1].state = PlayState::Paused;
        s.stamp(20_000);
        assert_eq!(s.read_at, 0, "không còn clip nào chạy");
    }

    #[test]
    fn applies_pushed_changes() {
        let mut s = parse_state(SAMPLE).unwrap();
        assert!(s.apply_tally("2100"));
        assert_eq!(s.inputs[0].tally, Tally::Preview);
        assert_eq!(s.inputs[1].tally, Tally::Program);
        assert!(!s.apply_tally("21"), "số input đổi thì phải đọc lại");

        s.apply_act("Overlay2", Some(4), 1.0);
        assert!(
            s.inputs[2].overlays.is_empty(),
            "kênh chuyển sang input khác"
        );
        assert_eq!(s.inputs[3].overlays, [2]);
        s.apply_act("Overlay2", Some(4), 0.0);
        assert!(s.inputs[3].overlays.is_empty());
        s.apply_act("InputPlaying", Some(2), 0.0);
        assert_eq!(s.inputs[1].state, PlayState::Paused);
        s.apply_act("InputAudio", Some(1), 0.0);
        assert_eq!(s.inputs[0].muted, Some(true));
        s.apply_act("Recording", None, 0.0);
        assert!(!s.recording);
        s.apply_act("KhôngBiết", Some(99), 1.0);
    }
}

#[cfg(test)]
mod console_tests {
    use super::*;

    // Tên thẻ và thuộc tính theo bộ đọc XML của Companion, vì tài liệu vMix không có ví dụ.
    const CONSOLE: &str = "<vmix><inputs>\
        <input key=\"a\" number=\"1\" type=\"Audio\" title=\"Micro\" muted=\"False\" volume=\"24.01\" meterF1=\"0.0625\" meterF2=\"0\"/>\
        <input key=\"b\" number=\"2\" type=\"Video\" title=\"Clip\" muted=\"False\" volume=\"6,25\" meterF1=\"0\" meterF2=\"0\"/>\
        <input key=\"c\" number=\"3\" type=\"Image\" title=\"Logo\" volume=\"100\"/>\
        <input key=\"r\" number=\"4\" type=\"Replay\" title=\"Replay\">Replay\
        <replay live=\"False\" recording=\"True\" channelMode=\"AB\" eventsA=\"3\" eventsB=\"1\" cameraA=\"5\" cameraB=\"16\" speed=\"0.5\" speedA=\"0,25\" speedB=\"1\">\
        <timecode>x</timecode><timecodeA>2026-12-28T19:30:05.120</timecodeA><timecodeB>y</timecodeB></replay></input></inputs>\
        <external>True</external><multiCorder>False</multiCorder><fullscreen>True</fullscreen>\
        <streaming channel1=\"True\" channel2=\"False\" channel3=\"False\">True</streaming>\
        <audio><busB volume=\"1E-06\" muted=\"True\" meterF1=\"1\" meterF2=\"0.5\"/><master volume=\"100\" muted=\"False\" meterF1=\"0\" meterF2=\"0\"/><headphones volume=\"1\"/></audio>\
        <outputs><output type=\"output\" number=\"2\" source=\"Input\" inputNumber=\"4\" mix=\"0\" ndi=\"True\"/><output type=\"fullscreen\" number=\"1\" source=\"Mix\" mix=\"3\"/><other/></outputs></vmix>";

    #[test]
    fn reads_the_console() {
        let s = parse_state(CONSOLE).unwrap();
        // XML ghi biên độ, app cần vị trí fader. Số lấy từ ví dụ của vMix: 70 thành 24,01.
        let volumes: Vec<_> = s.inputs.iter().map(|i| i.volume).collect();
        assert_eq!(volumes, [Some(70), Some(50), None, None]);
        let buses: Vec<_> = s.buses.iter().map(|b| (b.bus, b.volume, b.muted)).collect();
        assert_eq!(buses, [('M', 100, false), ('B', 1, true)]);
        assert_eq!(s.streams, [true, false, false]);
        assert!(s.streaming && s.external && s.fullscreen && !s.multi_corder);
        let [two, full] = &s.outputs[..] else {
            panic!("{:?}", s.outputs)
        };
        assert_eq!((two.number, two.input, two.ndi), (2, Some(4), true));
        assert_eq!((full.kind.as_str(), full.mix), ("fullscreen", Some(3)));
        let replay = s.replay.unwrap();
        assert!(replay.recording && !replay.live);
        assert_eq!(replay.channel, ReplayChannel::Both);
        assert_eq!((replay.camera_a, replay.camera_b), (5, 16));
        assert_eq!(
            (replay.speed_a, replay.speed_b, replay.events_a),
            (25, 100, 3)
        );

        let levels = parse_levels(CONSOLE).unwrap();
        assert_eq!(levels.inputs.len(), 1, "input đang im không có mặt");
        assert_eq!(levels.inputs["a"], [500, 0]);
        assert_eq!(levels.buses[&'B'], [1000, 841]);
        assert_eq!(levels.time_a, "2026-12-28T19:30:05.120");
    }

    #[test]
    fn follows_pushed_console_changes() {
        let mut s = parse_state(CONSOLE).unwrap();
        assert!(!s.apply_act("MasterAudio", None, 0.0));
        assert!(!s.apply_act("BusBAudio", None, 1.0));
        assert!(s.buses[0].muted && !s.buses[1].muted);
        assert!(!s.apply_act("Fullscreen", None, 0.0) && !s.fullscreen);
        assert!(!s.apply_act("ReplayQuadMode", None, 1.0));
        assert_eq!(s.replay.as_ref().unwrap().quad, Some(true));
        // Sự kiện không nói đủ thì phải đọc lại.
        for (name, input) in [("InputVolume", Some(1)), ("MasterVolume", None)] {
            assert!(s.apply_act(name, input, 0.5), "{name}");
        }
        assert!(s.apply_act("Streaming", None, 0.0) && !s.streaming);
        assert!(s.apply_act("ReplayACamera3", None, 1.0));
        assert_eq!(s.inputs[0].volume, Some(70), "không đoán thang của ACTS");
    }
}
