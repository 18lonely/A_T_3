//! Xuất cấu hình Companion (F-33, FR-75): bày nút theo mẫu deck rồi viết ra file nhập được.
//!
//! Định dạng theo mã nguồn công khai của Bitfocus Companion v5.1.5, tra ngày 28/12/2026:
//! `shared-lib/lib/Model/{ExportModel,ButtonModel,EntityModel,StyleLayersModel}.ts`,
//! `companion/lib/ImportExport/{Constants,Import,ImportFixup}.ts` và module `generic-http` v3.2.0.
//!
//! **Giữ nút quay camera.** Companion chỉ gửi lúc bấm và lúc thả. Nó có vòng lặp chạy theo điều kiện
//! "nút đang bấm", nhưng khi deck bị rút dây hoặc mất mạng lúc đang giữ, Companion không báo thả
//! (`Surface/Handler.ts`, hàm `unload`), nên vòng lặp chạy mãi và camera không dừng. Như vậy trái
//! BR-36, vì vậy mỗi lần bấm ở đây chỉ nhích một nấc.

use std::collections::BTreeMap;

use base64::{Engine, prelude::BASE64_STANDARD};
use domain::{CueColor, CueItem, ItemBody, OVERLAY_CHANNELS, Plan, category_id};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ts_rs::TS;

use crate::{
    Face, Glyph, draw,
    text::{item_label, t, with},
};

/// Phiên bản Companion đã đối chiếu (R5).
pub const COMPANION_VERSION: &str = "5.1.5";
/// Module Companion dùng để gọi HTTP.
pub const HTTP_MODULE: &str = "3.2.0";
/// `FILE_VERSION` trong `ImportExport/Constants.ts`.
const FILE_VERSION: u32 = 12;
/// `lastUpgradeIndex` của generic-http 3.2.0, vốn có bốn bước nâng cấp.
const UPGRADES: i32 = 3;
const CONNECTION: &str = "recmedia-director";
/// Giữ chừng này mới chạy, với những lệnh lỡ tay thì hỏng cả show.
const HOLD_MS: u32 = 1000;
/// Đồng hồ trên deck lệch tối đa 250 ms (FR-31).
const FAST_MS: u32 = 200;
const SLOW_MS: u32 = 500;
/// Ảnh "còn lại" có mặt trên thanh dưới của chừng này trang đầu. Companion hỏi ảnh của mọi trang,
/// kể cả trang không hiện, nên không đặt ở tất cả.
const CLOCK_PAGES: usize = 12;
const MAX_PAGES: usize = 60;
/// Chừng này dòng overlay thêm đầu tiên đổi màu theo vMix, cũng để Companion không hỏi quá nhiều ảnh.
/// Các dòng sau vẫn bấm được.
const LIVE_EXTRAS: usize = 24;

/// Năm mẫu deck của mục 11.7.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DeckModel {
    Mini,
    #[default]
    Standard,
    Xl,
    Plus,
    PlusXl,
}

impl DeckModel {
    /// Hàng × cột của các phím.
    pub fn grid(self) -> (usize, usize) {
        match self {
            Self::Mini => (2, 3),
            Self::Standard => (3, 5),
            Self::Xl => (4, 8),
            Self::Plus => (2, 4),
            Self::PlusXl => (4, 9),
        }
    }

    /// Cột của từng núm xoay. Dải màn hình nằm ngay dưới các phím, núm nằm dưới dải đó. Theo
    /// `node-elgato-stream-deck`, `packages/core/src/models/definitions.ts`.
    fn encoders(self) -> &'static [usize] {
        match self {
            Self::Plus => &[0, 1, 2, 3],
            Self::PlusXl => &[0, 2, 3, 5, 6, 8],
            _ => &[],
        }
    }

    /// Deck dưới 3 hàng 5 cột không có trang PTZ (UC-21).
    pub fn has_ptz(self) -> bool {
        let (rows, columns) = self.grid();
        rows >= 3 && columns >= 5
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DeckPageKind {
    Cue,
    Play,
    Replay,
    Ptz,
    Ovl,
    Cat,
    Ctrl,
}

const KINDS: [DeckPageKind; 7] = {
    use DeckPageKind::*;
    [Cue, Play, Replay, Ptz, Ovl, Cat, Ctrl]
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeckOptions {
    pub model: DeckModel,
    pub pages: Vec<DeckPageKind>,
    /// Còn chừng này giây thì ảnh thời gian đổi đỏ, 5–60.
    pub warn_seconds: u8,
}

/// Camera đang khai báo trong app, chỉ cần tên và preset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Camera {
    pub presets: Vec<(u8, String)>,
}

/// Những gì cần để bày nút.
pub struct DeckContent<'a> {
    pub plan: &'a Plan,
    /// Camera đang chọn trong app.
    pub camera: Option<Camera>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Post {
        path: &'static str,
        body: Value,
    },
    /// Sang trang cách trang này chừng này trang, nên nhập vào chỗ nào trong Companion cũng đúng.
    Page(i32),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeckKey {
    pub row: usize,
    pub column: usize,
    pub face: Face,
    /// Ảnh hỏi lại từ app: đường dẫn và chu kỳ mili giây.
    pub live: Option<(String, u32)>,
    pub press: Vec<Act>,
    /// Chạy khi giữ một giây.
    pub hold: Vec<Act>,
    pub left: Vec<Act>,
    pub right: Vec<Act>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeckPage {
    pub kind: DeckPageKind,
    pub name: String,
    pub keys: Vec<DeckKey>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Deck {
    pub model: DeckModel,
    pub pages: Vec<DeckPage>,
    /// Số nút lệnh không còn chỗ, vì kế hoạch quá dài.
    pub skipped: usize,
}

fn post(path: &'static str, body: Value) -> Vec<Act> {
    vec![Act::Post { path, body }]
}

fn plan(cmd: &str) -> Vec<Act> {
    post("/api/plan/cmd", json!({ "cmd": cmd }))
}

fn replay(cmd: &str, value: Value) -> Vec<Act> {
    let mut body = Map::from_iter([("cmd".to_owned(), cmd.into())]);
    if !value.is_null() {
        body.insert("value".into(), value);
    }
    post("/api/replay/cmd", body.into())
}

fn ptz(cmd: &str, value: Value) -> Vec<Act> {
    let mut body = Map::from_iter([("cmd".to_owned(), cmd.into())]);
    if !value.is_null() {
        body.insert("value".into(), value);
    }
    post("/api/ptz/cmd", body.into())
}

fn mixer(name: &str) -> Vec<Act> {
    post("/api/mixer/fn", json!({ "fn": name }))
}

fn key(face: Face, press: Vec<Act>) -> DeckKey {
    DeckKey {
        face,
        press,
        ..DeckKey::default()
    }
}

/// Lệnh lỡ tay thì hỏng cả show: phải giữ một giây.
fn hold(face: Face, act: Vec<Act>) -> DeckKey {
    DeckKey {
        face: face.caption(t("deck-hold")),
        hold: act,
        ..DeckKey::default()
    }
}

impl DeckKey {
    fn live(mut self, name: &str, every: u32) -> Self {
        self.live = Some((format!("/api/plan/img/{name}.png"), every));
        self
    }

    fn at(mut self, row: usize, column: usize) -> Self {
        (self.row, self.column) = (row, column);
        self
    }
}

/// Cùng giá trị với `--cue-…` trong `tokens.css`.
fn cue_color(color: CueColor) -> u32 {
    let name = serde_json::to_value(color).ok();
    match name.as_ref().and_then(Value::as_str).unwrap_or_default() {
        "blue" => 0x3b_82f6,
        "cyan" => 0x06_b6d4,
        "turquoise" => 0x14_b8a6,
        "green" => 0x22_a35a,
        "lime" => 0x84_cc16,
        "yellow" => 0xea_b308,
        "amber" => 0xd9_7706,
        "orange" => 0xf9_7316,
        "red" => 0xe5_484d,
        "pink" => 0xec_4899,
        "violet" => 0xa8_55f7,
        "indigo" => 0x63_66f1,
        "grayLight" => 0xb6_bfca,
        "gray" => 0x7f_8a99,
        "grayDark" => 0x4b_5563,
        _ => 0xe8_ecf1,
    }
}

/// Phím bấm được, và mã của nó không bị Companion hiểu là biến.
fn pressable(item: &CueItem) -> bool {
    let runs = !matches!(item.body, ItemBody::Text | ItemBody::LineBreak);
    runs && !item.id.is_empty() && !item.id.contains('$')
}

fn cue_keys(plan: &Plan) -> Vec<DeckKey> {
    let mut keys = Vec::new();
    for (index, cue) in plan.cues.iter().enumerate() {
        let number = index + 1;
        let stripe = cue.color.map(cue_color);
        let jump = post("/api/plan/cmd", json!({"cmd": "cue", "value": number}));
        let mut head = hold(Face::text(&cue.name), jump);
        // Cue nào cũng có tên, nên dòng nhỏ dành cho số cue và cách bấm.
        head.face.caption = with("deck-cue", &[("number", &number.to_string())]);
        head.face.stripe = stripe;
        keys.push(head);
        for item in cue.items.iter().filter(|item| pressable(item)) {
            let mut fire = key(
                Face::text(item_label(item)),
                post("/api/fire", json!({ "buttonId": item.id })),
            );
            fire.face.stripe = stripe;
            keys.push(fire);
        }
    }
    keys
}

fn play_keys() -> Vec<DeckKey> {
    let word = |id: &str| Face::text(t(id));
    vec![
        key(word("play-start").glyph(Glyph::Play), plan("toggle")).live("play", SLOW_MS),
        key(Face::text("GO").glyph(Glyph::Go), plan("go")).live("go", FAST_MS),
        key(word("play-stop").glyph(Glyph::Stop), plan("stop")),
        key(word("deck-current"), Vec::new()).live("current", SLOW_MS),
        key(word("deck-remaining"), Vec::new()).live("remaining", FAST_MS),
        key(word("deck-next"), Vec::new()).live("next", SLOW_MS),
        key(word("play-wait"), plan("waittoggle")),
        hold(word("deck-cue-prev"), plan("prev")),
        hold(word("deck-cue-next"), plan("next")),
    ]
}

fn replay_keys(plan: &Plan) -> Vec<DeckKey> {
    let setup = &plan.replay;
    let times: [u8; 3] = match setup.times {
        domain::ReplayTimes::Standard => [5, 10, 20],
        domain::ReplayTimes::Long => [10, 20, 30],
        domain::ReplayTimes::Quick => [3, 5, 10],
    };
    let mut keys = vec![
        DeckKey {
            face: Face::text("REPLAY REC"),
            hold: replay("rec", Value::Null),
            ..DeckKey::default()
        }
        .live("replayrec", SLOW_MS),
        key(
            Face::text(t("play-stop")).glyph(Glyph::Stop),
            replay("stop", Value::Null),
        ),
    ];
    for camera in 1..=setup.cameras {
        let own = setup.names.get(&camera.to_string());
        let name = own.cloned().unwrap_or_else(|| format!("Cam {camera}"));
        for seconds in times {
            let quick = replay("quick", json!({"camera": camera, "seconds": seconds}));
            let length = with("deck-seconds", &[("seconds", &seconds.to_string())]);
            keys.push(key(Face::text(length).caption(&name), quick));
        }
    }
    let simple = [
        ("IN", "markin", Value::Null),
        ("OUT", "markout", Value::Null),
        ("LIVE", "live", Value::Null),
        ("NOW", "now", Value::Null),
        ("25%", "speed", json!(25)),
        ("50%", "speed", json!(50)),
        ("100%", "speed", json!(100)),
    ];
    for (label, cmd, value) in simple {
        keys.push(key(Face::text(label), replay(cmd, value)));
    }
    let last = Face::text(t("deck-replay-last"));
    keys.push(key(last, replay("playlastout", Value::Null)));
    keys
}

fn nudge(way: &str, glyph: Glyph) -> DeckKey {
    key(Face::default().glyph(glyph), ptz("nudge", json!(way)))
}

fn preset_keys(camera: Option<&Camera>) -> Vec<DeckKey> {
    let presets = (1..=8u8).map(|number| {
        let own = camera.into_iter().flat_map(|c| &c.presets);
        let name = own
            .filter(|(n, name)| *n == number && !name.is_empty())
            .map(|(_, name)| name.clone())
            .next();
        let face = Face::text(name.unwrap_or_else(|| number.to_string()));
        DeckKey {
            face: face.caption(format!("Preset {number}")),
            press: ptz("preset", json!(number)),
            hold: ptz("store", json!(number)),
            ..DeckKey::default()
        }
    });
    presets.collect()
}

/// Hướng quay phải nằm đúng chỗ tay quen, nên trang này xếp tay thay vì xếp lần lượt.
fn ptz_pages(model: DeckModel, camera: Option<&Camera>) -> Vec<Vec<DeckKey>> {
    let (rows, columns) = model.grid();
    let home = || {
        key(
            Face::text("HOME").glyph(Glyph::Home),
            ptz("home", Value::Null),
        )
    };
    let halt = || {
        key(
            Face::text(t("play-stop")).glyph(Glyph::Stop),
            ptz("stop", Value::Null),
        )
    };
    let zoom_in = || nudge("zoomin", Glyph::ZoomIn);
    let zoom_out = || nudge("zoomout", Glyph::ZoomOut);
    let step = |cmd: &str, glyph| key(Face::text("CAM").glyph(glyph), ptz(cmd, Value::Null));
    let active = || key(Face::text(t("panel-ptz")), Vec::new()).live("cam", SLOW_MS);
    let presets = preset_keys(camera);
    if rows < 4 {
        // Bốn phím mũi tên xếp như trên bàn phím máy tính.
        let pad = vec![
            zoom_out().at(0, 0),
            nudge("up", Glyph::Arrow(0)).at(0, 1),
            zoom_in().at(0, 2),
            home().at(0, 3),
            step("camprev", Glyph::Back).at(0, 4),
            nudge("left", Glyph::Arrow(270)).at(1, 0),
            nudge("down", Glyph::Arrow(180)).at(1, 1),
            nudge("right", Glyph::Arrow(90)).at(1, 2),
            halt().at(1, 3),
            step("camnext", Glyph::Forward).at(1, 4),
            active().at(rows - 1, 3),
        ];
        let mut second: Vec<_> = presets
            .into_iter()
            .enumerate()
            .map(|(index, key)| key.at(index / 4, index % 4))
            .collect();
        second.push(active().at(0, 4));
        second.push(key(Face::text("AF"), ptz("focusauto", Value::Null)).at(1, 4));
        return vec![pad, second];
    }
    let focus = |way: &str, id: &str| key(Face::text(t(id)), ptz("nudge", json!(way)));
    let mut pad = vec![
        nudge("upleft", Glyph::Arrow(315)).at(0, 0),
        nudge("up", Glyph::Arrow(0)).at(0, 1),
        nudge("upright", Glyph::Arrow(45)).at(0, 2),
        nudge("left", Glyph::Arrow(270)).at(1, 0),
        home().at(1, 1),
        nudge("right", Glyph::Arrow(90)).at(1, 2),
        nudge("downleft", Glyph::Arrow(225)).at(2, 0),
        nudge("down", Glyph::Arrow(180)).at(2, 1),
        nudge("downright", Glyph::Arrow(135)).at(2, 2),
        zoom_in().at(0, 3),
        zoom_out().at(1, 3),
        halt().at(2, 3),
        focus("focusfar", "deck-focus-far").at(0, 4),
        focus("focusnear", "deck-focus-near").at(1, 4),
        key(Face::text("AF"), ptz("focusauto", Value::Null)).at(2, 4),
        step("camprev", Glyph::Back).at(rows - 1, 3),
        active().at(rows - 1, 4),
        step("camnext", Glyph::Forward).at(rows - 1, 5),
    ];
    let wide = columns - 5;
    pad.extend(
        presets
            .into_iter()
            .enumerate()
            .map(|(index, key)| key.at(index / wide, 5 + index % wide)),
    );
    vec![pad]
}

fn overlay_keys(plan: &Plan) -> Vec<DeckKey> {
    let assigned = &plan.overlays.channels;
    let channels: Vec<usize> = match assigned.is_empty() {
        true => (1..=OVERLAY_CHANNELS).collect(),
        false => assigned.iter().map(|o| usize::from(o.channel)).collect(),
    };
    let keys = channels.into_iter().map(|channel| {
        let fire = post("/api/fire", json!({ "buttonId": format!("ovl:{channel}") }));
        key(Face::text(format!("OVL {channel}")), fire).live(&format!("ovl{channel}"), SLOW_MS)
    });
    let mut keys: Vec<_> = keys.collect();
    let extras = &plan.overlays.extras;
    // Companion hiểu dấu $ là biến, và mã còn nằm trong địa chỉ ảnh.
    let safe = |id: &str| {
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
        !id.is_empty() && id.chars().all(plain)
    };
    keys.extend(
        extras
            .iter()
            .filter(|o| safe(&o.id))
            .enumerate()
            .map(|(index, extra)| {
                let id = &extra.id;
                let face = Face::text(&extra.input.title).caption(format!("OVL {}", extra.channel));
                let fire = post("/api/fire", json!({ "buttonId": format!("extra:{id}") }));
                match index < LIVE_EXTRAS {
                    true => key(face, fire).live(&format!("extra-{id}"), SLOW_MS),
                    false => key(face, fire),
                }
            }),
    );
    keys
}

fn category_keys(plan: &Plan) -> Vec<DeckKey> {
    let fixed = [
        ("All", 0x6b_7280),
        ("Red", 0xdc_2626),
        ("Green", 0x16_a34a),
        ("Orange", 0xea_580c),
        ("Purple", 0x7c_3aed),
        ("Aqua", 0x08_91b2),
        ("Blue", 0x25_63eb),
    ];
    let labels = &plan.category_labels;
    let fire = |id: &str| post("/api/fire", json!({ "buttonId": format!("cat:{id}") }));
    let mut keys: Vec<_> = fixed
        .into_iter()
        .map(|(id, color)| {
            let label = labels.get(id).cloned();
            let label = label.unwrap_or_else(|| t(&format!("category-{id}")));
            let mut key = key(Face::text(label), fire(id));
            key.face.stripe = Some(color);
            key
        })
        .collect();
    // Danh mục Custom chỉ hiện khi có nhãn (FR-36).
    let custom = (1..=16).filter_map(|n| category_id(&format!("Custom{n}")));
    keys.extend(custom.filter_map(|id| Some(key(Face::text(labels.get(&id)?), fire(&id)))));
    keys
}

fn control_keys() -> Vec<DeckKey> {
    let switch = |label: &str, name: &str, image: &str| {
        DeckKey {
            face: Face::text(label),
            hold: mixer(name),
            ..DeckKey::default()
        }
        .live(image, SLOW_MS)
    };
    let master = |by: i32, label: &str| {
        let body = json!({"id": "bus:M", "step": by});
        key(
            Face::text(label).caption("MASTER"),
            post("/api/mixer/set", body),
        )
    };
    vec![
        switch("REC", "StartStopRecording", "rec"),
        switch("STREAM", "StartStopStreaming", "stream"),
        switch("FTB", "FadeToBlack", "ftb"),
        switch("EXT", "StartStopExternal", "ext"),
        switch("MULTI CORDER", "StartStopMultiCorder", "multicorder"),
        switch("FULL SCREEN", "Fullscreen", "fullscreen"),
        master(-5, "−5"),
        master(5, "+5"),
    ]
}

/// Núm xoay: nhãn, xoay trái, xoay phải, bấm núm.
fn encoder_keys(
    model: DeckModel,
    page: usize,
    pages: usize,
    kinds: &[DeckPageKind],
) -> Vec<DeckKey> {
    let (rows, _) = model.grid();
    let step = |by: i32| post("/api/mixer/set", json!({"id": "bus:M", "step": by}));
    let has = |kind| kinds.contains(&kind);
    let turn = |face: Face, left, right, press| DeckKey {
        face,
        left,
        right,
        press,
        ..DeckKey::default()
    };
    let first = -(page as i32);
    let mut knobs = vec![
        turn(
            Face::text(format!("{}/{pages}", page + 1)).caption(t("deck-knob-page")),
            vec![Act::Page(back(page, pages))],
            vec![Act::Page(on(page, pages))],
            vec![Act::Page(first)],
        ),
        turn(
            Face::text("MASTER").caption(t("deck-knob-level")),
            step(-2),
            step(2),
            Vec::new(),
        ),
    ];
    if has(DeckPageKind::Replay) {
        knobs.push(turn(
            Face::text("JOG").caption("REPLAY"),
            replay("jog", json!(-1)),
            replay("jog", json!(1)),
            replay("playpause", Value::Null),
        ));
        knobs.push(turn(
            Face::text("SPEED").caption("REPLAY"),
            replay("speedstep", json!(-5)),
            replay("speedstep", json!(5)),
            replay("live", Value::Null),
        ));
    }
    if has(DeckPageKind::Ptz) {
        knobs.push(turn(
            Face::text("PAN").caption("PTZ"),
            ptz("nudge", json!("left")),
            ptz("nudge", json!("right")),
            ptz("home", Value::Null),
        ));
        knobs.push(turn(
            Face::text("TILT").caption("PTZ"),
            ptz("nudge", json!("down")),
            ptz("nudge", json!("up")),
            ptz("stop", Value::Null),
        ));
    }
    let columns = model.encoders().iter();
    let placed = knobs.into_iter().zip(columns).flat_map(|(knob, column)| {
        // Chữ nằm trên dải màn hình, còn núm thì không có hình.
        let label = key(knob.face.clone(), Vec::new()).at(rows, *column);
        [label, knob.at(rows + 1, *column)]
    });
    placed.collect()
}

fn on(page: usize, pages: usize) -> i32 {
    if page + 1 < pages { 1 } else { -(page as i32) }
}

fn back(page: usize, pages: usize) -> i32 {
    if page > 0 { -1 } else { pages as i32 - 1 }
}

/// Bày mọi trang đã chọn.
pub fn companion_deck(content: &DeckContent, options: &DeckOptions) -> Deck {
    let model = options.model;
    let (rows, columns) = model.grid();
    let warn = options.warn_seconds.clamp(5, 60);
    let wanted: Vec<_> = KINDS
        .into_iter()
        .filter(|kind| options.pages.contains(kind))
        .filter(|kind| *kind != DeckPageKind::Ptz || model.has_ptz())
        .collect();
    // Hàng cuối: trang trước, GO, thời gian còn lại, trang sau.
    let clock = columns >= 5;
    let bar = if clock { 4 } else { 3 };
    let cells: Vec<(usize, usize)> = (0..rows * columns - bar)
        .map(|index| match index.checked_sub((rows - 1) * columns) {
            None => (index / columns, index % columns),
            Some(rest) => (rows - 1, bar - 1 + rest),
        })
        .collect();
    let mut skipped = 0;
    let mut pages: Vec<DeckPage> = Vec::new();
    for kind in &wanted {
        let kind = *kind;
        let flat = match kind {
            DeckPageKind::Cue => cue_keys(content.plan),
            DeckPageKind::Play => play_keys(),
            DeckPageKind::Replay => replay_keys(content.plan),
            DeckPageKind::Ovl => overlay_keys(content.plan),
            DeckPageKind::Cat => category_keys(content.plan),
            DeckPageKind::Ctrl => control_keys(),
            DeckPageKind::Ptz => Vec::new(),
        };
        let mut sheets: Vec<Vec<DeckKey>> = match kind {
            DeckPageKind::Ptz => ptz_pages(model, content.camera.as_ref()),
            _ => flat
                .chunks(cells.len())
                .map(|sheet| {
                    let placed = sheet.iter().cloned().zip(&cells);
                    placed
                        .map(|(key, (row, column))| key.at(*row, *column))
                        .collect()
                })
                .collect(),
        };
        // Chỉ trang Cue có thể dài tới mức này. Các trang sau vẫn phải còn chỗ.
        let most = match kind {
            DeckPageKind::Cue => MAX_PAGES - 20,
            _ => 20,
        };
        skipped += sheets.iter().skip(most).map(Vec::len).sum::<usize>();
        sheets.truncate(most);
        let count = sheets.len();
        for (index, keys) in sheets.into_iter().enumerate() {
            let title = t(&format!("deck-page-{}", kind_id(kind)));
            let name = match count {
                1 => title,
                _ => format!("{title} {}/{count}", index + 1),
            };
            pages.push(DeckPage { kind, name, keys });
        }
    }
    let count = pages.len();
    let kinds: Vec<_> = pages.iter().map(|page| page.kind).collect();
    for (index, page) in pages.iter_mut().enumerate() {
        let last = rows - 1;
        let go_to = |by: i32| match by {
            0 => Vec::new(),
            by => vec![Act::Page(by)],
        };
        // Giữ phím sang trang thì nhảy hẳn sang phần kế, ví dụ từ Cue sang Phát.
        let jump =
            |target: Option<usize>| go_to(target.map_or(0, |target| target as i32 - index as i32));
        let next = kinds
            .iter()
            .skip(index)
            .position(|kind| *kind != kinds[index]);
        let own = kinds.iter().position(|kind| *kind == kinds[index]);
        let before = own.and_then(|own| own.checked_sub(1));
        let before = before.and_then(|at| kinds.iter().position(|kind| *kind == kinds[at]));
        let face = |glyph, target: i32| {
            let at = (index as i32 + target).rem_euclid(count as i32);
            Face::text(t(&format!("deck-page-{}", kind_id(kinds[at as usize])))).glyph(glyph)
        };
        let mut previous = key(
            face(Glyph::Back, back(index, count)),
            go_to(back(index, count)),
        );
        previous.hold = jump(before);
        let mut forward = key(
            face(Glyph::Forward, on(index, count)),
            go_to(on(index, count)),
        );
        forward.hold = jump(next.map(|by| index + by));
        page.keys.push(previous.at(last, 0));
        page.keys
            .push(key(Face::text("GO").glyph(Glyph::Go), plan("go")).at(last, 1));
        if clock && index < CLOCK_PAGES {
            let left = key(Face::text(t("deck-remaining")), Vec::new());
            page.keys.push(left.live("remaining", FAST_MS).at(last, 2));
        }
        page.keys.push(forward.at(last, columns - 1));
        page.keys.extend(encoder_keys(model, index, count, &wanted));
        for key in &mut page.keys {
            if let Some((path, _)) = &mut key.live
                && path.ends_with("/remaining.png")
            {
                path.push_str(&format!("?warn={warn}"));
            }
        }
        page.keys.sort_by_key(|key| (key.row, key.column));
    }
    Deck {
        model,
        pages,
        skipped,
    }
}

/// Một phím trong màn xem trước.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeckKeyView {
    pub row: usize,
    pub column: usize,
    /// Ảnh nút, dạng `data:`.
    pub picture: String,
    /// Ảnh tự cập nhật khi Companion nối được với app.
    pub live: bool,
    /// Phải giữ một giây.
    pub hold: bool,
    /// Núm xoay.
    pub knob: bool,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeckPreview {
    pub rows: usize,
    pub columns: usize,
    /// Tên mọi trang, theo thứ tự.
    pub pages: Vec<String>,
    /// Các phím của trang đang xem.
    pub keys: Vec<DeckKeyView>,
    /// Số nút lệnh không còn chỗ.
    pub skipped: usize,
    pub ptz: bool,
    pub companion: &'static str,
}

impl Deck {
    /// Một trang để xem trước, đúng những ảnh sẽ nằm trong file.
    pub fn preview(&self, page: usize) -> DeckPreview {
        let (rows, columns) = self.model.grid();
        let keys = self.pages.get(page).into_iter().flat_map(|page| &page.keys);
        let keys = keys.map(|key| DeckKeyView {
            row: key.row,
            column: key.column,
            picture: data_url(&key.face),
            live: key.live.is_some(),
            hold: !key.hold.is_empty(),
            knob: !key.left.is_empty() || !key.right.is_empty(),
        });
        DeckPreview {
            rows,
            columns,
            keys: keys.collect(),
            pages: self.pages.iter().map(|page| page.name.clone()).collect(),
            skipped: self.skipped,
            ptz: self.model.has_ptz(),
            companion: COMPANION_VERSION,
        }
    }
}

fn data_url(face: &Face) -> String {
    format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(draw(face))
    )
}

fn kind_id(kind: DeckPageKind) -> &'static str {
    match kind {
        DeckPageKind::Cue => "cue",
        DeckPageKind::Play => "play",
        DeckPageKind::Replay => "replay",
        DeckPageKind::Ptz => "ptz",
        DeckPageKind::Ovl => "ovl",
        DeckPageKind::Cat => "cat",
        DeckPageKind::Ctrl => "ctrl",
    }
}

fn fixed(value: impl Into<Value>) -> Value {
    json!({"value": value.into(), "isExpression": false})
}

fn action(id: String, act: &Act) -> Value {
    match act {
        Act::Post { path, body } => json!({
            "type": "action",
            "id": id,
            "definitionId": "post",
            "connectionId": CONNECTION,
            "options": {
                "url": fixed(*path),
                "body": fixed(body.to_string()),
                "header": fixed(""),
                "contenttype": fixed("application/json"),
                "jsonResultDataVariable": fixed(""),
                "result_stringify": fixed(true),
                "statusCodeVariable": fixed(""),
            },
            "upgradeIndex": UPGRADES,
        }),
        Act::Page(by) => json!({
            "type": "action",
            "id": id,
            "definitionId": "set_page",
            "connectionId": "internal",
            "options": {
                "surfaceId": fixed("self"),
                "page": {"value": format!("$(this:page) + {by}"), "isExpression": true},
            },
        }),
    }
}

fn control(id: &str, key: &DeckKey) -> Value {
    let list = |set: &str, acts: &[Act]| -> Value {
        let acts = acts.iter().enumerate();
        acts.map(|(index, act)| action(format!("{id}-{set}{index}"), act))
            .collect()
    };
    let mut sets = Map::new();
    let turns = !key.left.is_empty() || !key.right.is_empty();
    // Có việc cho lần giữ thì việc bấm thường phải chờ tới lúc thả, nếu không cả hai cùng chạy.
    let (down, up): (&[Act], &[Act]) = match key.hold.is_empty() {
        true => (&key.press, &[]),
        false => (&[], &key.press),
    };
    sets.insert("down".into(), list("d", down));
    sets.insert("up".into(), list("u", up));
    let mut held = Vec::new();
    if !key.hold.is_empty() {
        sets.insert(HOLD_MS.to_string(), list("h", &key.hold));
        held.push(HOLD_MS);
    }
    if turns {
        sets.insert("rotate_left".into(), list("l", &key.left));
        sets.insert("rotate_right".into(), list("r", &key.right));
    }
    let picture = data_url(&key.face);
    let feedbacks: Vec<Value> = key
        .live
        .iter()
        .map(|(path, every)| {
            json!({
                "type": "feedback",
                "id": format!("{id}-f"),
                "definitionId": "imageFromUrl",
                "connectionId": CONNECTION,
                "options": {
                    "url": fixed(path.as_str()),
                    "header": fixed(""),
                    "interval": fixed(*every),
                },
                "isInverted": fixed(false),
                "styleOverrides": [{
                    "overrideId": format!("{id}-o"),
                    "elementId": "image",
                    "elementProperty": "base64Image",
                    // Với feedback dạng `advanced`, đây là tên giá trị nó trả về.
                    "override": fixed("png64"),
                }],
                "upgradeIndex": UPGRADES,
            })
        })
        .collect();
    json!({
        "type": "button-layered",
        "options": {
            "stepProgression": "auto",
            "stepExpression": "",
            "rotaryActions": turns,
            "canModifyStyleInApis": false,
            "notes": "",
        },
        "style": {"layers": [
            {
                "id": "canvas",
                "name": "Canvas",
                "usage": "auto",
                "type": "canvas",
                // Ảnh đã có đủ chữ, không cần thanh trên cùng của Companion.
                "decoration": fixed("none"),
                "showStatusIcons": fixed("default"),
            },
            {
                "id": "image",
                "name": "Image",
                "usage": "auto",
                "type": "image",
                "pinnedProperties": ["base64Image", "halign", "valign"],
                "enabled": fixed(true),
                "opacity": fixed(100),
                "x": fixed(0),
                "y": fixed(0),
                "width": fixed(100),
                "height": fixed(100),
                "rotation": fixed(0),
                "base64Image": fixed(picture),
                "halign": fixed("center"),
                "valign": fixed("center"),
                "fillMode": fixed("fit"),
            },
        ]},
        "feedbacks": feedbacks,
        "steps": {"0": {"action_sets": sets, "options": {"runWhileHeld": held}}},
        "localVariables": [],
    })
}

/// Nội dung file `.companionconfig`.
///
/// `base` là địa chỉ của app, ví dụ `http://127.0.0.1:8570`. `pin` là `None` thì ô mật khẩu của kết
/// nối để trống cho người dùng tự điền trong Companion.
pub fn companion_config(deck: &Deck, base: &str, pin: Option<&str>, version: &str) -> Value {
    let (rows, columns) = deck.model.grid();
    let below = if deck.model.encoders().is_empty() {
        0
    } else {
        2
    };
    let pages = deck.pages.iter().enumerate().map(|(index, page)| {
        let number = index + 1;
        let mut controls: BTreeMap<usize, Map<String, Value>> = BTreeMap::new();
        for key in &page.keys {
            let id = format!("rmd-{number}-{}-{}", key.row, key.column);
            let row = controls.entry(key.row).or_default();
            row.insert(key.column.to_string(), control(&id, key));
        }
        let page = json!({
            "id": format!("rmd-page-{number}"),
            "name": page.name,
            "controls": controls,
            "gridSize": {
                "minColumn": 0,
                "maxColumn": columns - 1,
                "minRow": 0,
                "maxRow": rows + below - 1,
            },
        });
        (number.to_string(), page)
    });
    json!({
        "version": FILE_VERSION,
        "type": "full",
        "companionBuild": format!("RecMedia Director {version}"),
        "pages": pages.collect::<Map<_, _>>(),
        "triggers": {},
        "triggerCollections": [],
        "custom_variables": {},
        "customVariablesCollections": [],
        "expressionVariables": {},
        "expressionVariablesCollections": [],
        "instances": {
            CONNECTION: {
                "label": "recmedia",
                "moduleId": "generic-http",
                "moduleVersionId": HTTP_MODULE,
                "updatePolicy": "stable",
                "isFirstInit": false,
                "enabled": true,
                "sortOrder": 0,
                "lastUpgradeIndex": UPGRADES,
                "config": {
                    "prefix": base.trim_end_matches('/'),
                    "proxyAddress": "",
                    "rejectUnauthorized": true,
                    "insecureHTTPParser": false,
                    "authType": "basic",
                    "authUser": "companion",
                },
                "secrets": {"authPassword": pin.unwrap_or_default()},
            },
        },
        "connectionCollections": [],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{Cue, ExtraOverlay, InputRef};
    use std::{collections::HashSet, sync::Arc};

    fn plan(cues: usize) -> Plan {
        let mut plan = Plan::new("Đêm nhạc");
        for number in 1..=cues {
            let input = InputRef {
                key: format!("k{number}"),
                number: number as u32,
                title: format!("Cam {number}"),
                ..Default::default()
            };
            let mut items = vec![
                CueItem::new("Nhắc MC $(internal:time_hms)", ItemBody::Text),
                CueItem::new("", ItemBody::vmix("Cut", Some(input.clone()))),
                CueItem::new("", ItemBody::vmix("Fade", Some(input))),
            ];
            for (index, item) in items.iter_mut().enumerate() {
                item.id = format!("i{number}-{index}");
            }
            plan.cues.push(Arc::new(Cue {
                id: format!("c{number}"),
                name: format!("Phỏng vấn {number}"),
                color: Some(CueColor::Blue),
                items,
                ..Default::default()
            }));
        }
        plan
    }

    fn deck(model: DeckModel, plan: &Plan) -> Deck {
        let content = DeckContent {
            plan,
            camera: Some(Camera {
                presets: vec![(2, "Sân khấu".into())],
            }),
        };
        let options = DeckOptions {
            model,
            pages: KINDS.into(),
            warn_seconds: 3,
        };
        companion_deck(&content, &options)
    }

    const MODELS: [DeckModel; 5] = {
        use DeckModel::*;
        [Mini, Standard, Xl, Plus, PlusXl]
    };

    #[test]
    fn every_key_has_its_own_place_on_every_deck() {
        let plan = plan(9);
        for model in MODELS {
            let deck = deck(model, &plan);
            let (rows, columns) = model.grid();
            assert_eq!(deck.skipped, 0);
            let count = deck.pages.len() as i32;
            for (index, page) in deck.pages.iter().enumerate() {
                let mut seen = HashSet::new();
                for key in &page.keys {
                    let place = (key.row, key.column);
                    assert!(seen.insert(place), "{model:?} {} {place:?}", page.name);
                    let knob = model.encoders().contains(&key.column) && key.row <= rows + 1;
                    assert!(key.row < rows && key.column < columns || knob, "{place:?}");
                    // Mọi phím sang trang phải tới một trang có thật.
                    let acts = [&key.press, &key.hold, &key.left, &key.right];
                    for act in acts.into_iter().flatten() {
                        if let Act::Page(by) = act {
                            assert!((0..count).contains(&(index as i32 + by)), "{model:?} {by}");
                        }
                    }
                }
                for place in [(rows - 1, 0), (rows - 1, 1), (rows - 1, columns - 1)] {
                    assert!(seen.contains(&place), "thanh dưới của {}", page.name);
                }
            }
            let ptz = deck.pages.iter().any(|page| page.kind == DeckPageKind::Ptz);
            assert_eq!(ptz, !matches!(model, DeckModel::Mini | DeckModel::Plus));
            // Đi tới bằng phím sang trang thì qua đủ mọi trang rồi về đầu.
            let mut at = 0;
            for _ in 0..count {
                let keys = &deck.pages[at as usize].keys;
                let next = keys
                    .iter()
                    .find(|k| (k.row, k.column) == (rows - 1, columns - 1));
                let Some(Act::Page(by)) = next.unwrap().press.first() else {
                    panic!("thiếu phím sang trang");
                };
                at += by;
            }
            assert_eq!(at, 0);
        }
    }

    #[test]
    fn a_huge_plan_is_cut_and_says_so() {
        let deck = deck(DeckModel::Mini, &plan(100));
        assert!(deck.pages.len() <= MAX_PAGES);
        assert_eq!(deck.skipped, 300 - 3 * (MAX_PAGES - 20));
        let clocks = |page: &DeckPage| page.keys.iter().filter(|k| k.live.is_some()).count();
        assert!(deck.pages.iter().map(clocks).sum::<usize>() < 40);
    }

    #[test]
    fn extra_overlays_follow_the_channels() {
        let mut plan = plan(1);
        plan.overlays.extras = (1..=30)
            .map(|number| ExtraOverlay {
                // Mã lạ trong file sửa tay không được lọt vào Companion.
                id: match number {
                    2 => "$(internal:time_hms)".into(),
                    _ => format!("a-{number}"),
                },
                channel: 3,
                input: InputRef {
                    title: format!("Khách {number}"),
                    ..Default::default()
                },
            })
            .collect();
        let deck = deck(DeckModel::Xl, &plan);
        let pages = deck.pages.iter().filter(|p| p.kind == DeckPageKind::Ovl);
        let fires = |key: &&DeckKey| {
            matches!(
                &key.press[..],
                [Act::Post {
                    path: "/api/fire",
                    ..
                }]
            )
        };
        let keys: Vec<_> = pages.flat_map(|p| &p.keys).filter(fires).collect();
        assert_eq!(keys.len(), 8 + 29);
        let first = keys[8];
        assert_eq!(
            first.press,
            post("/api/fire", json!({"buttonId": "extra:a-1"}))
        );
        let live = first.live.as_ref().unwrap();
        assert_eq!(live.0, "/api/plan/img/extra-a-1.png");
        let live = keys.iter().filter(|key| key.live.is_some()).count();
        assert_eq!(live, 8 + LIVE_EXTRAS);
    }

    #[test]
    fn dangerous_commands_need_a_long_press() {
        let deck = deck(DeckModel::Xl, &plan(2));
        for key in deck.pages.iter().flat_map(|page| &page.keys) {
            let risky = |act: &Act| match act {
                Act::Post { path, body } => {
                    let cmd = body["cmd"].as_str().unwrap_or_default();
                    match *path {
                        "/api/mixer/fn" => true,
                        "/api/plan/cmd" => matches!(cmd, "cue" | "next" | "prev"),
                        "/api/replay/cmd" => cmd == "rec",
                        "/api/ptz/cmd" => cmd == "store",
                        _ => false,
                    }
                }
                Act::Page(_) => false,
            };
            assert!(!key.press.iter().any(risky), "{key:?}");
            // Không có lệnh nào giữ camera quay liên tục, chỉ có nhích từng nấc (BR-36).
            let held = |act: &Act| {
                matches!(act, Act::Post { path: "/api/ptz/cmd", body }
                if ["left", "right", "up", "down", "move", "zoomin", "zoomout"].contains(&body["cmd"].as_str().unwrap()))
            };
            assert!(!key.press.iter().chain(&key.hold).any(held));
        }
    }

    #[test]
    fn the_pin_is_only_written_when_asked() {
        let deck = deck(DeckModel::Standard, &plan(1));
        let config = companion_config(&deck, "http://127.0.0.1:8570/", None, "0.1.0");
        let connection = &config["instances"][CONNECTION];
        assert_eq!(connection["secrets"]["authPassword"], "");
        assert_eq!(connection["config"]["prefix"], "http://127.0.0.1:8570");
        let config = companion_config(&deck, "http://x", Some("482913"), "0.1.0");
        assert_eq!(config.to_string().matches("482913").count(), 1);
        // Chữ trong kế hoạch chỉ nằm trong ảnh, nên Companion không thể hiểu nhầm là biến của nó.
        assert!(!config.to_string().contains("$(internal"));
    }
}
