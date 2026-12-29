//! Bộ nhập một chiều file `.dplan`.
//!
//! Khóa của file cũ có lúc viết `input_key`, có lúc `inputKey`, nên so khớp sau khi
//! bỏ gạch dưới và hạ chữ thường. Trường chưa dùng tới được giữ trong `kept`
//! và ghi vào biên bản nhập (FR-05).

use std::{collections::BTreeMap, sync::Arc};

use base64::{Engine, prelude::BASE64_STANDARD};
use domain::{
    AfterCue, Contact, Cue, CueColor, CueItem, CueOverlay, HttpMethod, InputRef, ItemBody,
    LabelledValue, OverlayMode, Plan, ShowInfo, ShowOverlay, ShowOverlays, category_id,
    find_function, new_id, parse_clock, parse_length,
};
use serde::Serialize;
use serde_json::{Map, Value};
use thumbs::Thumbs;
use ts_rs::TS;

use crate::FileError;

#[derive(Clone, Debug, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ImportReport {
    pub cues: usize,
    /// Lệnh, ô văn bản và dòng ngắt.
    pub items: usize,
    pub notes: Vec<ImportNote>,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ImportNote {
    pub code: ImportNoteCode,
    pub detail: String,
    /// Tên cue gặp đầu tiên, trống nếu thuộc phần thông tin chung.
    pub cue: String,
    pub count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ImportNoteCode {
    /// Thời lượng hoặc giờ không đọc được, đặt về 0.
    BadTime,
    BadColor,
    /// Lệnh rỗng hoặc thiếu địa chỉ, bị bỏ.
    CommandDropped,
    /// Lệnh chỉ ghi số input, không có khóa.
    InputByNumber,
    /// Hàm vMix không có trong danh mục, vẫn giữ.
    UnknownFunction,
    /// Overlay chương trình đang bật nhưng chưa gán input, bị bỏ.
    OverlayWithoutInput,
    /// Phần app chưa làm tới, vẫn giữ trong file.
    KeptForLater,
    /// Trường lạ, vẫn giữ trong file.
    UnknownField,
    /// Ảnh thu nhỏ hỏng hoặc không gắn với input nào, bị bỏ.
    BadThumbnail,
}

/// Các phần đã biết, sẽ dùng ở giai đoạn sau.
const LATER: &[&str] = &[
    "banner",
    "controllergroups",
    "audiobus",
    "audiofade",
    "letvizcommands",
    "transitionoffset",
    "videolistdurations",
    "webcontrollerenabled",
];

pub fn import(yaml: &str) -> Result<(Plan, ImportReport, Thumbs), FileError> {
    // File cũ nhúng ảnh thu nhỏ thẳng vào từng lệnh nên có thể rất lớn.
    let options = serde_saphyr::options! { budget: None };
    let root: Value =
        serde_saphyr::from_str_with_options(yaml, options).map_err(FileError::not_plan)?;
    let mut root = Fields::from(root).ok_or_else(|| FileError::not_plan("không phải YAML"))?;
    if !root.has("cues") && !root.has("header") {
        return Err(FileError::not_plan("thiếu cues và header"));
    }

    let mut notes = Notes::default();
    let mut header = root
        .take("header")
        .and_then(Fields::from)
        .unwrap_or_default();
    let mut info = read_info(&mut header, &mut notes);
    let mut overlays = read_overlays(&mut header, &mut notes);
    let category_labels = read_category_labels(&mut header);
    let name = root.text("name");
    let mut cues: Vec<Cue> = root
        .list("cues")
        .into_iter()
        .filter_map(Fields::from)
        .map(|cue| read_cue(cue, &mut notes))
        .collect();
    name_overlay_inputs(&mut overlays, &mut cues);
    root.ignore(&["version", "description", "created", "modified"]);
    header.ignore(&["created", "modified"]);
    notes.cue.clear();
    info.kept = header.keep(&mut notes);
    info.kept.extend(root.keep(&mut notes));

    let name = [&name, &info.show]
        .into_iter()
        .find(|n| !n.is_empty())
        .cloned()
        .unwrap_or_else(|| "Kế hoạch".into());
    let plan = Plan {
        name,
        info,
        overlays,
        category_labels,
        cues: cues.into_iter().map(Arc::new).collect(),
        ..Plan::new("")
    };
    let thumbs = std::mem::take(&mut notes.thumbs);
    let report = ImportReport {
        cues: plan.cues.len(),
        items: plan.cues.iter().map(|c| c.items.len()).sum(),
        notes: notes.finish(),
    };
    Ok((plan, report, thumbs))
}

fn read_info(header: &mut Fields, notes: &mut Notes) -> ShowInfo {
    let defaults = ShowInfo::default();
    let mut clock = |text: String| {
        let seconds = parse_clock(&text);
        if seconds.is_none() && !text.is_empty() {
            notes.add(ImportNoteCode::BadTime, &text);
        }
        seconds
    };
    let start = clock(header.text("von")).unwrap_or(0);
    let end = clock(header.text("bis"));
    let mut contacts: Vec<_> = header
        .list("kontakte")
        .into_iter()
        .filter_map(Fields::from)
        .map(|mut c| Contact {
            name: c.text("name"),
            fields: labelled(c.list("felder")),
        })
        .collect();
    // Bản rất cũ có hai liên hệ với các ô cố định.
    for (key, number) in [("kontakt1", 1), ("kontakt2", 2)] {
        let Some(mut old) = header.take(key).and_then(Fields::from) else {
            continue;
        };
        let fields: Vec<_> = [
            ("produktion", "Sản xuất"),
            ("ansprechpartner", "Người liên hệ"),
            ("ithotline", "Hỗ trợ IT"),
            ("tecarena", "Kỹ thuật"),
            ("tonvip", "Âm thanh VIP"),
            ("tonlindner", "Âm thanh"),
        ]
        .into_iter()
        .map(|(key, label)| LabelledValue {
            label: label.into(),
            value: old.text(key),
        })
        .filter(|f| !f.value.is_empty())
        .collect();
        if !fields.is_empty() {
            contacts.push(Contact {
                name: format!("Liên hệ {number}"),
                fields,
            });
        }
    }
    header.ignore(&["laenge"]);
    ShowInfo {
        show: header.text("sendung"),
        production_no: header.text("prod_nr"),
        version: header.text("version"),
        date: read_date(&header.text("datum")),
        start,
        end,
        name_column: header.text("live_grafik_column_name"),
        custom_fields: labelled(header.list("basis_daten_extra")),
        schedule: header
            .list("termine")
            .iter()
            .map(plain)
            .filter(|line| !line.is_empty())
            .collect(),
        contacts,
        logo_svg: Some(header.text("custom_logo")).filter(|logo| logo.contains("<svg")),
        drag_effect: Some(header.text("default_drag_transition"))
            .filter(|effect| find_function(effect).is_some())
            .unwrap_or(defaults.drag_effect),
        still_seconds: header
            .text("default_image_duration")
            .parse()
            .ok()
            .filter(|s| (1..=3600).contains(s))
            .unwrap_or(defaults.still_seconds),
        fade: defaults.fade,
        buses: defaults.buses,
        rewind: header.text("auto_restart_before_playback") == "true",
        kept: BTreeMap::new(),
    }
}

fn read_overlays(header: &mut Fields, notes: &mut Notes) -> ShowOverlays {
    let mut channels: Vec<ShowOverlay> = Vec::new();
    for mut overlay in header
        .list("show_overlays")
        .into_iter()
        .filter_map(Fields::from)
    {
        let channel = overlay.number("channel");
        let active = overlay.text("active") == "true";
        let input = read_input(&overlay.text("input_key"), None, notes);
        match (u8::try_from(channel), input) {
            (Ok(channel @ 1..=8), Some(input)) => channels.push(ShowOverlay {
                channel,
                input,
                active,
                mode: match overlay.text("mode").as_str() {
                    "no_cue" => OverlayMode::YieldToCue,
                    _ => OverlayMode::Always,
                },
            }),
            // Bản gốc lúc này bật input đang ở Preview, tức là hình bất kỳ.
            _ if active => {
                notes.add(ImportNoteCode::OverlayWithoutInput, &channel.to_string());
            }
            _ => {}
        }
    }
    channels.sort_by_key(|o| o.channel);
    channels.dedup_by_key(|o| o.channel);
    ShowOverlays {
        channels,
        ..Default::default()
    }
}

/// Nhãn của danh mục không có thật được để lại cho `kept`.
fn read_category_labels(header: &mut Fields) -> BTreeMap<String, String> {
    let Some(mut labels) = header.take("category_labels").and_then(Fields::from) else {
        return BTreeMap::new();
    };
    let known: Vec<_> = labels.0.keys().filter_map(|key| category_id(key)).collect();
    let read = known
        .into_iter()
        .map(|id| (id.clone(), labels.text(&id)))
        .filter(|(_, label)| !label.is_empty())
        .collect();
    if !labels.0.is_empty() {
        let rest = Value::Object(labels.0);
        header.0.insert("category_labels".into(), rest);
    }
    read
}

/// File cũ chỉ ghi khóa input của overlay. Lấy tên và số từ lệnh dùng cùng input, nếu có.
fn name_overlay_inputs(overlays: &mut ShowOverlays, cues: &mut [Cue]) {
    let named: BTreeMap<String, InputRef> = cues
        .iter()
        .flat_map(|cue| &cue.items)
        .filter_map(|item| match &item.body {
            ItemBody::Vmix {
                input: Some(input), ..
            } if !input.title.is_empty() => Some((input.key.clone(), input.clone())),
            _ => None,
        })
        .collect();
    let borrowed = cues.iter_mut().flat_map(|cue| &mut cue.overlays);
    let inputs = borrowed.filter_map(|o| o.input.as_mut());
    for input in inputs.chain(overlays.channels.iter_mut().map(|o| &mut o.input)) {
        if let Some(found) = named.get(&input.key) {
            *input = found.clone();
        }
    }
}

/// Mỗi mục là số kênh, hoặc `{ channel, input_key }`.
fn read_cue_overlays(list: Vec<Value>, notes: &mut Notes) -> Vec<CueOverlay> {
    let mut overlays: Vec<_> = list
        .into_iter()
        .filter_map(|entry| {
            let (channel, input) = match Fields::from(entry.clone()) {
                Some(mut entry) => (
                    entry.number("channel"),
                    read_input(&entry.text("input_key"), None, notes),
                ),
                None => (plain(&entry).parse().unwrap_or(0), None),
            };
            let channel = u8::try_from(channel).ok().filter(|n| (1..=8).contains(n))?;
            Some(CueOverlay { channel, input })
        })
        .collect();
    overlays.sort_by_key(|o| o.channel);
    overlays.dedup_by_key(|o| o.channel);
    overlays
}

fn labelled(list: Vec<Value>) -> Vec<LabelledValue> {
    list.into_iter()
        .filter_map(Fields::from)
        .map(|mut f| LabelledValue {
            label: f.first_text(&["label", "field"]),
            value: f.text("value"),
        })
        .collect()
}

/// `28.12.2026` hoặc `2026-12-28` thành `2026-12-28`.
fn read_date(text: &str) -> String {
    let parts: Vec<&str> = text.split(['.', '-', '/']).collect();
    let (y, m, d) = match parts[..] {
        [y, m, d] if y.len() == 4 => (y, m, d),
        [d, m, y] if y.len() == 4 => (y, m, d),
        _ => return String::new(),
    };
    match (y.parse::<u32>(), m.parse::<u32>(), d.parse::<u32>()) {
        (Ok(y), Ok(m @ 1..=12), Ok(d @ 1..=31)) => format!("{y:04}-{m:02}-{d:02}"),
        _ => String::new(),
    }
}

fn read_cue(mut cue: Fields, notes: &mut Notes) -> Cue {
    let name = cue.text("live_grafik");
    let number = cue.text("pos");
    let name = if name.is_empty() {
        format!("Cue {number}")
    } else {
        name
    };
    notes.cue = name.clone();

    let length = cue.text("laenge");
    let seconds = parse_length(&length).unwrap_or_else(|| {
        if !length.is_empty() {
            notes.add(ImportNoteCode::BadTime, &length);
        }
        0
    });
    let color = cue.text("live_grafik_color");
    let mut items: Vec<_> = cue
        .list("vmix_commands")
        .into_iter()
        .chain(cue.list("transport_buttons"))
        .filter_map(Fields::from)
        .filter_map(|command| read_command(command, notes))
        .collect();
    items.extend(
        cue.list("text_links")
            .into_iter()
            .filter_map(Fields::from)
            .filter_map(|link| read_text_link(link, notes)),
    );
    let old_input = cue.text("vmix_input");
    let old_effect = old_function(&cue.text("vmix_effect"));
    if items.is_empty() && !old_input.is_empty() {
        let input = read_input(&old_input, None, notes);
        items.push(CueItem::new("", ItemBody::vmix(old_effect, input)));
    }
    if cue.peek("banner").is_some_and(banner_is_blank) {
        cue.ignore(&["banner"]);
    }
    cue.ignore(&["pos", "zeit", "zeit_bis", "label"]);

    let overlays = read_cue_overlays(cue.list("cue_overlays"), notes);
    let id = cue.text("id");
    Cue {
        id: if id.is_empty() { new_id() } else { id },
        name,
        length: seconds,
        color: read_color(&color, notes),
        segment: cue.text("beitrag"),
        location: cue.text("sendeort"),
        media: joined([
            cue.text("bayarena_tv"),
            cue.text("tonlindner"),
            cue.text("tonvip"),
        ]),
        recording: cue.text("aufzeichnung"),
        notes: cue.text("notes"),
        technical_notes: cue.text("technical_notes"),
        after: match cue.text("wait_mode").as_str() {
            "wait" => AfterCue::WaitGo,
            "loop" => AfterCue::LoopUntilGo,
            _ => AfterCue::Continue,
        },
        items,
        overlays,
        kept: cue.keep(notes),
    }
}

fn joined(parts: [String; 3]) -> String {
    parts
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn banner_is_blank(banner: &Value) -> bool {
    let Some(mut banner) = Fields::from(banner.clone()) else {
        return true;
    };
    banner.text("enabled") != "true"
        && banner.text("text").is_empty()
        && banner.text("media").is_empty()
}

fn read_color(name: &str, notes: &mut Notes) -> Option<CueColor> {
    Some(match name.to_lowercase().as_str() {
        "" | "standard" | "default" => return None,
        "blau" | "blue" => CueColor::Blue,
        "cyan" => CueColor::Cyan,
        "türkis" | "turquoise" => CueColor::Turquoise,
        "grün" | "green" => CueColor::Green,
        "lime" => CueColor::Lime,
        "gelb" | "yellow" => CueColor::Yellow,
        "amber" => CueColor::Amber,
        "orange" => CueColor::Orange,
        "rot" | "red" => CueColor::Red,
        "pink" => CueColor::Pink,
        "violett" | "violet" | "lila" | "purple" => CueColor::Violet,
        "indigo" => CueColor::Indigo,
        "grau hell" => CueColor::GrayLight,
        "grau mittel" | "grau" => CueColor::Gray,
        "grau dunkel" => CueColor::GrayDark,
        "schwarz/weiß" | "schwarz/weiss" | "schwarz" | "black" | "white" | "weiß" | "weiss" => {
            CueColor::Contrast
        }
        _ => {
            notes.add(ImportNoteCode::BadColor, name);
            return None;
        }
    })
}

/// Tên kiểu cũ viết hoa toàn bộ.
fn old_function(name: &str) -> String {
    match name {
        "CUT" => "Cut",
        "FADE" => "Fade",
        "WIPE" => "Wipe",
        "PREVIEW" | "" => "PreviewInput",
        "Stinger" => "Stinger1",
        other => other,
    }
    .into()
}

fn read_command(mut command: Fields, notes: &mut Notes) -> Option<CueItem> {
    let function = command.text("vmixCommand");
    let label = command.text("name");
    let mut params = command
        .take("params")
        .and_then(Fields::from)
        .unwrap_or_default();
    let mut data = command.take("vmixInputData").and_then(Fields::from);

    // Lấy cả hai ra trước, để ảnh không bị coi là trường lạ.
    let own = command.text("thumbnail");
    let of_input = data
        .as_mut()
        .map(|d| d.text("thumbnail"))
        .unwrap_or_default();
    let picture = if own.is_empty() { of_input } else { own };

    let body = match function.as_str() {
        "" => {
            notes.add(ImportNoteCode::CommandDropped, &label);
            return None;
        }
        "LineBreak" => ItemBody::LineBreak,
        "TextLabel" => ItemBody::Text,
        "HTTPRequest" => {
            let url = params.text("Url");
            if url.is_empty() {
                notes.add(ImportNoteCode::CommandDropped, &label);
                return None;
            }
            ItemBody::Http {
                method: match params.text("Method").to_uppercase().as_str() {
                    "POST" => HttpMethod::Post,
                    "PUT" => HttpMethod::Put,
                    "PATCH" => HttpMethod::Patch,
                    "DELETE" => HttpMethod::Delete,
                    _ => HttpMethod::Get,
                },
                url,
                content_type: params.text("ContentType"),
                body: params.text("Body"),
            }
        }
        _ => {
            let function = old_function(&function);
            let known = find_function(&function);
            if known.is_none() {
                notes.add(ImportNoteCode::UnknownFunction, &function);
            }
            let duration = [
                command.number("savedDurationMs"),
                command.number("inputDuration"),
                data.as_mut().map_or(0, |d| d.number("duration")),
            ]
            .into_iter()
            .find(|ms| *ms >= 1000);
            let reference = command.first_text(&["inputKey", "vmixInput"]);
            let input = if known.is_some_and(|f| !f.needs_input) {
                None
            } else {
                read_input(&reference, data.as_mut(), notes)
            };
            ItemBody::Vmix {
                params: read_params(&function, params),
                function,
                input,
                hold_ms: duration,
                as_text: command.text("isTextLink") == "true",
                no_fade: false,
                no_bus: false,
            }
        }
    };
    if !picture.is_empty() {
        notes.add_thumb(&body, &picture);
    }
    command.ignore(&[
        "id",
        "vmixInput",
        "inputKey",
        "inputTitle",
        "inputDuration",
        "savedDurationMs",
        "description",
        "category",
        "apiCall",
        "created",
        "isTextLink",
        "isLineBreak",
        "isTextLabel",
        "needsInput",
    ]);
    let mut item = CueItem::new(label, body);
    item.kept = command.keep(notes);
    Some(item)
}

fn read_params(function: &str, params: Fields) -> BTreeMap<String, String> {
    let mut params: BTreeMap<_, _> = params
        .0
        .into_iter()
        .map(|(key, value)| (key, plain(&value)))
        .filter(|(_, value)| !value.is_empty())
        .collect();
    // vMix nhận âm lượng và thời gian chung một tham số.
    if function == "SetVolumeFade" {
        let volume = params.remove("Value").unwrap_or_else(|| "100".into());
        let ms = params.remove("Duration").unwrap_or_else(|| "500".into());
        let value = if volume.contains(',') {
            volume
        } else {
            format!("{volume},{ms}")
        };
        params.insert("Value".into(), value);
    }
    params
}

fn read_text_link(mut link: Fields, notes: &mut Notes) -> Option<CueItem> {
    let mut data = link.take("inputData").and_then(Fields::from);
    let label = link.text("text");
    let input = read_input(&link.text("inputNumber"), data.as_mut(), notes);
    if label.is_empty() || input.is_none() {
        notes.add(ImportNoteCode::CommandDropped, &label);
        return None;
    }
    let mut body = ItemBody::vmix(old_function(&link.text("effect")), input);
    if let ItemBody::Vmix { as_text, .. } = &mut body {
        *as_text = true;
    }
    Some(CueItem::new(label, body))
}

/// `reference` là khóa GUID hoặc số input.
fn read_input(reference: &str, data: Option<&mut Fields>, notes: &mut Notes) -> Option<InputRef> {
    let mut input = InputRef::default();
    if let Some(data) = data {
        input = InputRef {
            key: data.text("key"),
            number: u32::try_from(data.number("number")).unwrap_or(0),
            title: data.text("title"),
            kind: data.text("type"),
        };
    }
    match reference.parse() {
        Ok(number) if input.number == 0 => input.number = number,
        Err(_) if input.key.is_empty() => input.key = reference.to_owned(),
        _ => {}
    }
    if input.key.is_empty() {
        if input.number == 0 {
            return None;
        }
        notes.add(ImportNoteCode::InputByNumber, &input.number.to_string());
    }
    Some(input)
}

/// Các khóa còn lại của một mục. Lấy ra khóa nào thì khóa đó coi như đã đọc.
#[derive(Default)]
struct Fields(Map<String, Value>);

impl Fields {
    fn from(value: Value) -> Option<Self> {
        match value {
            Value::Object(map) => Some(Self(map)),
            _ => None,
        }
    }

    fn key(&self, name: &str) -> Option<String> {
        let name = normal(name);
        self.0.keys().find(|key| normal(key) == name).cloned()
    }

    fn has(&self, name: &str) -> bool {
        self.key(name).is_some()
    }

    fn peek(&self, name: &str) -> Option<&Value> {
        self.0.get(&self.key(name)?)
    }

    fn take(&mut self, name: &str) -> Option<Value> {
        let mut found = None;
        // Có file ghi cả hai cách viết, lấy cái có nội dung.
        while let Some(key) = self.key(name) {
            let value = self.0.remove(&key);
            if found.as_ref().is_none_or(is_blank) {
                found = value;
            }
        }
        found
    }

    fn text(&mut self, name: &str) -> String {
        self.take(name).map(|v| plain(&v)).unwrap_or_default()
    }

    fn first_text(&mut self, names: &[&str]) -> String {
        names
            .iter()
            .map(|name| self.text(name))
            .find(|text| !text.is_empty())
            .unwrap_or_default()
    }

    fn number(&mut self, name: &str) -> u64 {
        self.take(name)
            .and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()))
            .map_or(0, |n| n.max(0.0) as u64)
    }

    fn list(&mut self, name: &str) -> Vec<Value> {
        match self.take(name) {
            Some(Value::Array(list)) => list,
            _ => Vec::new(),
        }
    }

    fn ignore(&mut self, names: &[&str]) {
        for name in names {
            self.take(name);
        }
    }

    /// Phần chưa ai đọc: giữ lại những gì có nội dung và ghi vào biên bản.
    fn keep(&mut self, notes: &mut Notes) -> BTreeMap<String, Value> {
        let rest = std::mem::take(&mut self.0);
        rest.into_iter()
            .filter(|(_, value)| !is_blank(value))
            .inspect(|(key, _)| {
                let known = LATER.contains(&normal(key).as_str());
                let code = if known {
                    ImportNoteCode::KeptForLater
                } else {
                    ImportNoteCode::UnknownField
                };
                notes.add(code, key);
            })
            .collect()
    }
}

fn normal(key: &str) -> String {
    key.replace('_', "").to_lowercase()
}

fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_owned(),
        Value::Number(_) | Value::Bool(_) => value.to_string(),
        _ => String::new(),
    }
}

fn is_blank(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(list) => list.is_empty(),
        Value::Object(map) => map.values().all(is_blank),
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::Bool(true) => false,
    }
}

#[derive(Default)]
struct Notes {
    cue: String,
    list: BTreeMap<(ImportNoteCode, String), (String, u32)>,
    thumbs: Thumbs,
}

impl Notes {
    fn add(&mut self, code: ImportNoteCode, detail: &str) {
        let entry = self
            .list
            .entry((code, detail.to_owned()))
            .or_insert_with(|| (self.cue.clone(), 0));
        entry.1 += 1;
    }

    /// Nhiều lệnh cùng input nhúng cùng một ảnh, nên chỉ đọc ảnh đầu tiên của mỗi input.
    fn add_thumb(&mut self, body: &ItemBody, picture: &str) {
        let key = match body {
            ItemBody::Vmix {
                input: Some(input), ..
            } if thumbs::valid_key(&input.key) => &input.key,
            _ => return self.add(ImportNoteCode::BadThumbnail, ""),
        };
        if self.thumbs.contains_key(key) {
            return;
        }
        // `data:image/jpeg;base64,…` hoặc chỉ phần base64.
        let base64 = picture.rsplit(',').next().unwrap_or_default();
        let thumb = BASE64_STANDARD
            .decode(base64.trim())
            .ok()
            .and_then(|bytes| thumbs::shrink(&bytes));
        match thumb {
            Some(thumb) => {
                self.thumbs.insert(key.clone(), thumb);
            }
            None => self.add(ImportNoteCode::BadThumbnail, ""),
        }
    }

    fn finish(self) -> Vec<ImportNote> {
        self.list
            .into_iter()
            .map(|((code, detail), (cue, count))| ImportNote {
                code,
                detail,
                cue,
                count,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// File do Directors Plan 1.42.226 lưu ra.
    #[test]
    fn reads_a_file_written_by_the_original_app() {
        let (plan, report, _) = import(include_str!("../tests/data/goc-1.42.dplan")).unwrap();
        assert_eq!(plan.name, "Mẫu nhập thử");
        assert_eq!(plan.info.date, "2026-12-28");
        assert_eq!((plan.info.start, plan.info.end), (59_400, Some(63_000)));
        assert_eq!(plan.info.schedule.len(), 1);
        assert_eq!(plan.info.contacts[0].fields[0].label, "Telefon");
        assert_eq!(plan.cues[1].name, "Cue 2");
        assert_eq!(plan.timing()[1].start, 59_700);
        assert_eq!((report.cues, report.items), (2, 0));
        assert_eq!(report.notes, [], "file sạch thì biên bản trống");
    }

    #[test]
    fn keeps_the_rewind_setting() {
        let file = include_str!("../tests/data/goc-1.42.dplan");
        let (plan, _, _) = import(file).unwrap();
        assert!(!plan.info.rewind);
        let on = file.replace("playback: false", "playback: true");
        let (plan, report, _) = import(&on).unwrap();
        assert!(plan.info.rewind);
        assert_eq!(report.notes, []);
    }

    /// File tự dựng theo cấu trúc đọc được từ app gốc, có đủ loại lệnh và cách viết khóa.
    #[test]
    fn reads_every_kind_of_command() {
        let (plan, report, thumbs) = import(include_str!("../tests/data/day-du.dplan")).unwrap();
        assert_eq!((report.cues, report.items), (3, 10));
        let [first, second, third] = &plan.cues[..] else {
            panic!()
        };
        assert_eq!(first.color, Some(CueColor::Turquoise));
        assert_eq!(first.after, AfterCue::WaitGo);
        assert_eq!(first.length, 930);
        assert_eq!(first.media, "Loa chính\nTai nghe VIP");

        let ItemBody::Vmix {
            function,
            input,
            params,
            hold_ms,
            ..
        } = &first.items[0].body
        else {
            panic!()
        };
        assert_eq!(function, "Fade");
        assert_eq!(params["Duration"], "1500");
        assert_eq!(
            *hold_ms,
            Some(12_480),
            "độ dài video khi chưa lưu thời lượng riêng"
        );
        let input = input.as_ref().unwrap();
        assert_eq!((input.number, input.title.as_str()), (7, "Phóng sự"));
        assert_eq!(input.key, "a1b2c3d4-0000-0000-0000-000000000007");

        let ItemBody::Vmix { params, .. } = &first.items[1].body else {
            panic!()
        };
        assert_eq!(params["Value"], "40,800");
        assert!(matches!(
            &first.items[2].body,
            ItemBody::Http {
                method: HttpMethod::Post,
                ..
            }
        ));
        assert_eq!(first.items[3].body, ItemBody::LineBreak);
        assert_eq!(first.items[4].body, ItemBody::Text);
        assert!(matches!(
            &first.items[5].body,
            ItemBody::Vmix { as_text: true, .. }
        ));

        assert_eq!(second.after, AfterCue::LoopUntilGo);
        let [logo, name] = &second.overlays[..] else {
            panic!()
        };
        assert_eq!((logo.channel, &logo.input), (1, &None));
        assert_eq!(
            (name.channel, name.input.as_ref().unwrap().key.as_str()),
            (2, "k5")
        );
        let [show] = &plan.overlays.channels[..] else {
            panic!()
        };
        assert_eq!((show.channel, show.active), (1, true));
        assert_eq!(show.mode, OverlayMode::YieldToCue);
        assert_eq!(show.input.title, "Phóng sự", "lấy tên từ lệnh cùng input");
        assert!(matches!(
            &second.items[0].body,
            ItemBody::Vmix {
                hold_ms: Some(7000),
                ..
            }
        ));
        assert_eq!(third.items.len(), 1, "input kiểu cũ thành một lệnh");

        use ImportNoteCode::*;
        let codes: Vec<_> = report
            .notes
            .iter()
            .map(|n| (n.code, n.detail.as_str(), n.count))
            .collect();
        assert_eq!(
            codes,
            [
                (BadTime, "năm phút", 1),
                (BadColor, "Magenta", 1),
                (CommandDropped, "Gọi thiếu địa chỉ", 1),
                (InputByNumber, "3", 2),
                (UnknownFunction, "HàmLạ", 1),
                (OverlayWithoutInput, "3", 1),
                (KeptForLater, "controller_groups", 1),
                (UnknownField, "category_labels", 1),
                (UnknownField, "truong_moi", 1),
                (BadThumbnail, "", 1),
            ]
        );
        assert_eq!(plan.category_labels["Custom1"], "Khách mời");
        assert_eq!(plan.info.kept["category_labels"]["1"], "Camera");
        assert_eq!(
            thumbs.keys().collect::<Vec<_>>(),
            ["a1b2c3d4-0000-0000-0000-000000000007"]
        );
    }

    #[test]
    fn rejects_other_files() {
        for text in ["", "xin chào", "a: 1", "[1, 2]", "a: [", "\u{0}\u{1}"] {
            assert!(import(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn reads_a_large_file_with_embedded_pictures() {
        let picture = "A".repeat(40_000);
        let mut yaml = String::from("name: Lớn\ncues:\n");
        for cue in 0..500 {
            yaml += &format!(
                "  - id: c{cue}\n    live_grafik: Cue {cue}\n    laenge: \"01:00\"\n    vmix_commands:\n"
            );
            for command in 0..10 {
                let picture = if command == 0 { &picture } else { "" };
                yaml += &format!(
                    "      - vmixCommand: Cut\n        inputKey: k{command}\n        thumbnail: \"{picture}\"\n"
                );
            }
        }
        let started = std::time::Instant::now();
        let (_, report, _) = import(&yaml).unwrap();
        println!(
            "{} MB trong {:?}",
            yaml.len() / 1_000_000,
            started.elapsed()
        );
        assert_eq!((report.cues, report.items), (500, 5000));
    }
}
