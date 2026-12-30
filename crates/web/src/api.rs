//! Các đường dẫn của HTTP API (mục 14.3 của đặc tả).

use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, atomic::AtomicBool},
};

use app_core::{
    CameraLight, Outcome, PlanCommand, PlanFault, PlayError, Player, Problem, Ptz, PtzCommand,
    PtzMove, ReplayCommand, ScoreRefused, Source, Strip, Switch, TickerProblem, TrackEdit,
    camera_inputs,
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{ConnectInfo, DefaultBodyLimit, FromRequestParts, Path, Query, State},
    http::{HeaderMap, StatusCode, header, request::Parts},
    middleware,
    response::{IntoResponse, Response, Sse, sse::KeepAlive},
    routing::{get, post},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use domain::{CueItem, ItemBody};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::{Denied, Hub, PlanStatus, Surface, deck, events, guard, score, surface};

const COOKIE: &str = "recmedia";
/// Trang của app luôn gửi header này. Biểu mẫu ở trang lạ không gửi được (mục 15.7).
const OWN_HEADER: &str = "x-recmedia";
const PIN_HEADER: &str = "x-dp-pin";
/// Nhiều hơn mức này thì chắc chắn không phải máy tính bảng của ê-kíp.
const MAX_DEVICES: usize = 64;

#[derive(Clone)]
pub struct Server {
    pub hub: Arc<Hub>,
    pub closed: Arc<AtomicBool>,
    pub stop: watch::Receiver<bool>,
}

pub fn router(server: Server) -> Router {
    Router::new()
        .route("/", get(page))
        .route("/logo.svg", get(logo))
        .route("/assets/{name}", get(asset))
        .route("/api/info", get(info))
        .route("/api/auth", post(login))
        .route("/api/version", get(version))
        .route("/api/surface", get(read_surface))
        .route("/api/fire", post(fire))
        .route("/api/plan", get(plan))
        .route("/api/plan/cmd", get(plan_command_get).post(plan_command))
        .route("/api/mixer", get(mixer))
        .route("/api/mixer/set", post(mixer_set))
        .route("/api/mixer/fn", post(mixer_function))
        .route("/api/replay", get(replay))
        .route(
            "/api/replay/cmd",
            get(replay_command_get).post(replay_command),
        )
        .route("/api/ptz", get(ptz))
        .route("/api/ptz/cmd", get(ptz_command_get).post(ptz_command))
        .route("/api/ptz/favs", get(ptz_favorites).post(ptz_favorite))
        .route("/api/ptz/track", get(ptz_tracks).post(ptz_track))
        .route("/api/ptz/cameras", get(ptz_cameras))
        .route("/api/ptz/vmix", get(ptz_vmix))
        .route("/api/plan/img/{name}", get(deck::picture))
        .merge(score::routes())
        .route("/api/thumb/{key}", get(thumb))
        .route("/api/events", get(stream))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn_with_state(server.clone(), guard::check))
        .with_state(server)
}

/// Lỗi trả về luôn có mã ở `error`, giao diện chọn câu.
pub(crate) enum Failed {
    /// 401: chưa có PIN hoặc phiên hợp lệ.
    Login(Denied),
    /// 400: lệnh lạ hoặc tham số sai.
    Bad(&'static str),
    /// 404: không có nút, cue hay ảnh này.
    Missing(&'static str),
    /// 409: hiểu lệnh nhưng lúc này không làm được.
    Play(PlayError),
    Problem(Problem),
    /// Bảng tỷ số không nhận lệnh, kèm lý do.
    Score(ScoreRefused),
    Ticker(TickerProblem),
    Busy,
}

impl From<Problem> for Failed {
    fn from(problem: Problem) -> Self {
        Self::Problem(problem)
    }
}

impl From<PlanFault> for Failed {
    fn from(fault: PlanFault) -> Self {
        match fault {
            PlanFault::Play(error) => Self::Play(error),
            PlanFault::NoCue => Self::Missing("noCue"),
            PlanFault::NotPlaying => Self::Bad("notPlaying"),
        }
    }
}

impl IntoResponse for Failed {
    fn into_response(self) -> Response {
        let (status, body) = match self {
            Self::Login(Denied::NoPin) => (StatusCode::UNAUTHORIZED, json!({"error": "noPin"})),
            Self::Login(Denied::Wrong { left }) => (
                StatusCode::UNAUTHORIZED,
                json!({"error": "badPin", "left": left}),
            ),
            Self::Login(Denied::Locked { seconds }) => (
                StatusCode::TOO_MANY_REQUESTS,
                json!({"error": "locked", "seconds": seconds}),
            ),
            Self::Bad(error) => (StatusCode::BAD_REQUEST, json!({"error": error})),
            Self::Missing(error) => (StatusCode::NOT_FOUND, json!({"error": error})),
            Self::Play(error) => (StatusCode::CONFLICT, json!({"error": error})),
            Self::Problem(problem) => (
                StatusCode::CONFLICT,
                json!({"error": "problem", "problem": problem}),
            ),
            Self::Score(reason) => {
                let bad = matches!(reason, ScoreRefused::BadValue | ScoreRefused::NotThisSport);
                let status = match bad {
                    true => StatusCode::BAD_REQUEST,
                    false => StatusCode::CONFLICT,
                };
                (status, json!({"error": "score", "reason": reason}))
            }
            Self::Ticker(reason) => (
                StatusCode::CONFLICT,
                json!({"error": "ticker", "reason": reason}),
            ),
            Self::Busy => (
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error": "tooManyDevices"}),
            ),
        };
        (status, Json(body)).into_response()
    }
}

pub(crate) type Answer = Result<Json<Value>, Failed>;

pub(crate) fn done() -> Answer {
    Ok(Json(json!({"ok": true})))
}

pub(crate) fn to_json(value: &impl Serialize) -> Answer {
    let value = serde_json::to_value(value);
    value.map(Json).map_err(|_| Failed::Bad("badValue"))
}

/// Người gọi đã đăng nhập. Mang theo bộ phát ghi đúng tên nguồn.
pub(crate) struct Caller {
    pub player: Player,
    pub source: Source,
}

impl Caller {
    fn new(server: &Server, source: Source) -> Self {
        Self {
            player: server.hub.player.by(source),
            source,
        }
    }
}

fn cookie(headers: &HeaderMap) -> Option<&str> {
    let all = headers.get_all(header::COOKIE).iter();
    all.filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(COOKIE)?.strip_prefix('='))
}

/// Tên và mật khẩu trong `Authorization: Basic`.
fn basic(headers: &HeaderMap) -> Option<(String, String)> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, code) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let text = String::from_utf8(BASE64_STANDARD.decode(code.trim()).ok()?).ok()?;
    let (name, secret) = text.split_once(':')?;
    Some((name.to_owned(), secret.to_owned()))
}

fn address(parts: &Parts) -> IpAddr {
    let info = parts.extensions.get::<ConnectInfo<SocketAddr>>();
    info.map_or(IpAddr::from([0, 0, 0, 0]), |info| info.0.ip())
}

impl FromRequestParts<Server> for Caller {
    type Rejection = Failed;

    /// PIN trong header là chương trình khác, phiên trong cookie là trang máy tính bảng.
    ///
    /// Trình duyệt tự gửi cookie cả khi trang lạ là nơi khởi xướng. Vì vậy chỉ có cookie thì chưa
    /// đủ để ra lệnh: phải là POST và có thêm header riêng của trang này.
    async fn from_request_parts(parts: &mut Parts, server: &Server) -> Result<Self, Failed> {
        let hub = &server.hub;
        let path = parts.uri.path();
        let pin = parts.headers.get(PIN_HEADER).and_then(|v| v.to_str().ok());
        let mut pin = pin.map(str::to_owned);
        let mut source = Source::Api;
        // Companion giữ PIN trong ô mật khẩu của kết nối và gửi theo kiểu Basic. Máy chủ không bao
        // giờ mời trình duyệt đăng nhập kiểu này, nên trang lạ không mượn được.
        if pin.is_none()
            && let Some((name, secret)) = basic(&parts.headers)
        {
            if name == "companion" {
                source = Source::Companion;
            }
            pin = Some(secret);
        }
        if pin.is_none() && path == "/api/events" {
            let query = Query::<PinQuery>::try_from_uri(&parts.uri);
            pin = query.ok().and_then(|query| query.0.pin);
        }
        let from = address(parts);
        if let Some(pin) = pin {
            let checked = hub.access.check_pin(&pin, from).await;
            checked.map_err(Failed::Login)?;
            return Ok(Self::new(server, source));
        }
        let commands = parts.method != axum::http::Method::GET || path.ends_with("/cmd");
        let own =
            parts.headers.contains_key(OWN_HEADER) && parts.method == axum::http::Method::POST;
        let session = cookie(&parts.headers).is_some_and(|token| hub.access.session_ok(token));
        match session && (!commands || own) {
            true => Ok(Self::new(server, Source::Tablet)),
            false => Err(Failed::Login(Denied::NoPin)),
        }
    }
}

#[derive(Deserialize)]
struct PinQuery {
    pin: Option<String>,
}

pub(crate) fn body<T: DeserializeOwned>(bytes: &Bytes) -> Result<T, Failed> {
    serde_json::from_slice(bytes).map_err(|_| Failed::Bad("badValue"))
}

// Trang điều khiển

pub(crate) fn file(server: &Server, name: &str, cache: &'static str) -> Response {
    match (server.hub.assets)(name) {
        Some((bytes, kind)) => {
            let headers = [
                (header::CONTENT_TYPE, kind),
                (header::CACHE_CONTROL, cache.to_owned()),
            ];
            (headers, bytes).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn page(State(server): State<Server>) -> Response {
    file(&server, "tablet.html", "no-cache")
}

async fn logo(State(server): State<Server>) -> Response {
    file(&server, "logo.svg", "max-age=3600")
}

/// Tên file có mã theo nội dung, nên giữ lại mãi được.
async fn asset(State(server): State<Server>, Path(name): Path<String>) -> Response {
    if name.contains(['/', '\\']) || name.contains("..") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let name = format!("assets/{name}");
    file(&server, &name, "max-age=31536000, immutable")
}

// Đăng nhập

async fn info(State(server): State<Server>, headers: HeaderMap) -> Json<Value> {
    let session = cookie(&headers).is_some_and(|token| server.hub.access.session_ok(token));
    Json(json!({
        "app": "RecMedia Director",
        "version": server.hub.version,
        "api": 1,
        "features": ["plan", "surface", "overlay", "category", "mixer", "outputs", "replay", "ptz", "track", "score", "ticker", "events"],
        "pin": true,
        "signedIn": session,
    }))
}

#[derive(Deserialize)]
struct Login {
    pin: String,
}

async fn login(
    State(server): State<Server>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Response, Failed> {
    if !headers.contains_key(OWN_HEADER) && !headers.contains_key(PIN_HEADER) {
        return Err(Failed::Bad("badHeader"));
    }
    let Login { pin } = body(&bytes)?;
    let access = &server.hub.access;
    access
        .check_pin(&pin, from.ip())
        .await
        .map_err(Failed::Login)?;
    let (token, lasts) = access.new_session();
    let cookie = format!(
        "{COOKIE}={token}; Path=/; Max-Age={}; HttpOnly; SameSite=Strict",
        lasts.as_secs()
    );
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({"ok": true}))).into_response())
}

// Bố cục nút

async fn version(_: Caller, State(server): State<Server>) -> Json<Value> {
    let surface = Surface::new(server.hub.player.plan().as_ref());
    let json = serde_json::to_string(&surface).unwrap_or_default();
    Json(json!({"version": surface::version(&json)}))
}

async fn read_surface(_: Caller, State(server): State<Server>) -> Answer {
    to_json(&Surface::new(server.hub.player.plan().as_ref()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fire {
    /// Mã của lệnh trong kế hoạch, `ovl:1` đến `ovl:8`, `extra:<mã dòng overlay thêm>`, hoặc `cat:Red`.
    button_id: String,
    /// Menu khi nhấn giữ: `restart` hoặc `playpause` (FR-72).
    #[serde(default)]
    alt: Option<String>,
}

async fn fire(caller: Caller, bytes: Bytes) -> Answer {
    let Fire { button_id, alt } = body(&bytes)?;
    let player = &caller.player;
    if let Some(channel) = button_id.strip_prefix("ovl:") {
        let channel = channel.parse().ok().filter(|n| (1..=8).contains(n));
        player
            .toggle_overlay(channel.ok_or(Failed::Bad("badValue"))?)
            .await?;
        return done();
    }
    if let Some(id) = button_id.strip_prefix("extra:") {
        let (extra, on) = player
            .extra_overlay(id)
            .ok_or(Failed::Missing("noButton"))?;
        let input = (!on).then_some(extra.input);
        player.show_overlay(extra.channel, input).await?;
        return done();
    }
    if let Some(name) = button_id.strip_prefix("cat:") {
        let name = domain::category_id(name).ok_or(Failed::Bad("badValue"))?;
        player.select_category(&name).await?;
        return done();
    }
    let plan = player.plan();
    let items = plan.iter().flat_map(|p| &p.cues).flat_map(|cue| &cue.items);
    let mut items = items.filter(|item| item.id == button_id && !button_id.is_empty());
    let item = items.next().cloned().ok_or(Failed::Missing("noButton"))?;
    let item = match alt.as_deref() {
        None | Some("") => item,
        Some("restart") => transport(&item, "Restart")?,
        Some("playpause") => transport(&item, "PlayPause")?,
        Some(_) => return Err(Failed::Bad("badValue")),
    };
    player.run_command(item).await?;
    done()
}

/// Lệnh phát cho input của một nút, không kèm việc về tiếng của kế hoạch.
fn transport(item: &CueItem, function: &str) -> Result<CueItem, Failed> {
    let ItemBody::Vmix {
        input: Some(input), ..
    } = &item.body
    else {
        return Err(Failed::Bad("noInput"));
    };
    let mut item = CueItem::new("", ItemBody::vmix(function, Some(input.clone())));
    item.id.clear();
    Ok(item)
}

// Phát chương trình

async fn plan(caller: Caller) -> Answer {
    to_json(&PlanStatus::read(&caller.player))
}

#[derive(Deserialize)]
struct Command {
    cmd: String,
    #[serde(default)]
    value: Value,
    /// Cue đang phát mà người bấm nhìn thấy, để hai máy cùng bấm GO chỉ đi một cue (TC-12).
    #[serde(default)]
    held: Option<String>,
    /// Nơi bắt đầu khi đang nghỉ.
    #[serde(default)]
    from: Option<String>,
}

async fn plan_command_get(
    caller: Caller,
    server: State<Server>,
    Query(command): Query<Command>,
) -> Answer {
    run_plan(&caller.player, &server.hub, command)
}

async fn plan_command(caller: Caller, server: State<Server>, bytes: Bytes) -> Answer {
    run_plan(&caller.player, &server.hub, body(&bytes)?)
}

pub(crate) fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn run_plan(player: &Player, hub: &Hub, command: Command) -> Answer {
    let Command {
        cmd,
        value,
        held,
        from,
    } = command;
    let command = match cmd.to_ascii_lowercase().as_str() {
        "go" => PlanCommand::Go { held, from },
        "stop" => PlanCommand::Stop,
        "play" => PlanCommand::Play { from },
        "pause" => PlanCommand::Pause,
        "resume" => PlanCommand::Resume,
        "toggle" => PlanCommand::Toggle { from },
        "next" => PlanCommand::Next,
        "prev" => PlanCommand::Prev,
        "cue" => {
            // Số cue như trên màn hình, tính từ 1.
            let value = number(&value).filter(|n| *n >= 1.0 && n.fract() == 0.0);
            PlanCommand::Cue(value.ok_or(Failed::Bad("badValue"))? as usize)
        }
        "wait" | "waittoggle" => PlanCommand::WaitToggle,
        "waiton" => PlanCommand::WaitOn,
        "waitoff" => PlanCommand::WaitOff,
        _ => return Err(Failed::Bad("badCommand")),
    };
    player.plan_command(command, &hub.edit)?;
    done()
}

// Mixer và đầu ra

async fn mixer(caller: Caller, State(server): State<Server>) -> Answer {
    let view = server.hub.connection.borrow().clone();
    let plan = caller.player.plan();
    let vmix = view.vmix.as_ref();
    let inputs = vmix.iter().flat_map(|v| &v.inputs);
    let inputs = inputs.filter(|i| i.volume.is_some()).map(|i| {
        json!({"id": format!("input:{}", i.key), "number": i.number, "name": i.title,
               "volume": i.volume, "muted": i.muted})
    });
    let buses = vmix
        .iter()
        .flat_map(|v| &v.buses)
        .map(|b| json!({"id": format!("bus:{}", b.bus), "volume": b.volume, "muted": b.muted}));
    let groups = plan.iter().flat_map(|p| &p.mixer.groups);
    let groups = groups.map(|g| json!({"id": format!("group:{}", g.id), "name": g.name}));
    Ok(Json(json!({
        "buses": buses.collect::<Vec<_>>(),
        "inputs": inputs.collect::<Vec<_>>(),
        "groups": groups.collect::<Vec<_>>(),
        "off": caller.player.mixer().off,
        "recording": vmix.is_some_and(|v| v.recording),
        "streaming": vmix.is_some_and(|v| v.streaming),
        "streams": vmix.map(|v| v.streams.clone()).unwrap_or_default(),
        "external": vmix.is_some_and(|v| v.external),
        "multiCorder": vmix.is_some_and(|v| v.multi_corder),
        "fullscreen": vmix.is_some_and(|v| v.fullscreen),
        "fadeToBlack": vmix.is_some_and(|v| v.fade_to_black),
        "outputs": vmix.map(|v| v.outputs.clone()).unwrap_or_default(),
    })))
}

/// `bus:M`, `input:<khóa>` hoặc `group:<mã>`.
fn strip(id: &str) -> Option<Strip> {
    let (kind, rest) = id.split_once(':')?;
    match kind {
        "bus" => rest.parse().ok().map(|bus| Strip::Bus { bus }),
        "input" => Some(Strip::Input { key: rest.into() }),
        "group" => Some(Strip::Group { id: rest.into() }),
        _ => None,
    }
}

#[derive(Deserialize)]
struct SetStrip {
    id: String,
    #[serde(default)]
    level: Option<f64>,
    /// Cộng hoặc trừ vào mức hiện tại, cho núm xoay.
    #[serde(default)]
    step: Option<i32>,
    #[serde(default)]
    on: Option<bool>,
}

async fn mixer_set(caller: Caller, bytes: Bytes) -> Answer {
    let SetStrip {
        id,
        level,
        step,
        on,
    } = body(&bytes)?;
    let strip = strip(&id).ok_or(Failed::Bad("badValue"))?;
    match (level, step, on) {
        (None, Some(step), None) if step.abs() <= 100 => caller.player.step_level(&strip, step)?,
        (Some(level), None, None) if (0.0..=100.0).contains(&level) => {
            caller.player.set_level(&strip, level.round() as u8)?;
        }
        (None, None, Some(on)) => caller.player.set_audible(&strip, on)?,
        _ => return Err(Failed::Bad("badValue")),
    }
    done()
}

#[derive(Deserialize)]
struct Function {
    #[serde(rename = "fn")]
    name: String,
    #[serde(default)]
    value: Value,
    /// Khóa input, chỉ dùng khi đặt nguồn đầu ra là một input.
    #[serde(default)]
    input: Option<String>,
}

/// Danh sách cho phép (mục 15.7): chỉ các hàm đầu ra ở đây, hàm khác bị từ chối.
fn allowed_switch(name: &str, stream: Option<u8>) -> Option<(Switch, bool)> {
    Some(match name {
        "StartRecording" => (Switch::Recording, true),
        "StopRecording" => (Switch::Recording, false),
        "StartStreaming" => (Switch::Streaming { stream }, true),
        "StopStreaming" => (Switch::Streaming { stream }, false),
        "StartExternal" => (Switch::External, true),
        "StopExternal" => (Switch::External, false),
        "StartMultiCorder" => (Switch::MultiCorder, true),
        "StopMultiCorder" => (Switch::MultiCorder, false),
        "FullscreenOn" => (Switch::Fullscreen, true),
        "FullscreenOff" => (Switch::Fullscreen, false),
        "FadeToBlackOn" => (Switch::FadeToBlack, true),
        "FadeToBlackOff" => (Switch::FadeToBlack, false),
        _ => return None,
    })
}

/// Tên các hàm đảo của vMix, cho nút bấm chỉ có một phím. App đọc trạng thái rồi gửi đúng lệnh bật
/// hoặc tắt.
fn toggled(name: &str, stream: Option<u8>) -> Option<Switch> {
    Some(match name {
        "FadeToBlack" => Switch::FadeToBlack,
        "Fullscreen" => Switch::Fullscreen,
        "StartStopRecording" => Switch::Recording,
        "StartStopStreaming" => Switch::Streaming { stream },
        "StartStopExternal" => Switch::External,
        "StartStopMultiCorder" => Switch::MultiCorder,
        _ => return None,
    })
}

async fn mixer_function(caller: Caller, bytes: Bytes) -> Answer {
    let function: Function = body(&bytes)?;
    // Như vMix: luồng tính từ 0, để trống là mọi luồng.
    let stream = match &function.value {
        Value::Null => None,
        value => {
            let value = number(value).filter(|n| (0.0..5.0).contains(n));
            Some(value.map_or(0, |n| n as u8 + 1))
        }
    };
    if let Some(switch) = toggled(&function.name, stream) {
        if stream == Some(0) {
            return Err(Failed::Bad("badValue"));
        }
        let on = caller.player.is_on(switch);
        caller.player.set_switch(switch, !on).await?;
        return done();
    }
    if let Some((switch, on)) = allowed_switch(&function.name, stream) {
        if stream == Some(0) {
            return Err(Failed::Bad("badValue"));
        }
        caller.player.set_switch(switch, on).await?;
        return done();
    }
    let output = function.name.strip_prefix("Set").map(|name| match name {
        "OutputExternal2" => "external2".to_owned(),
        "OutputFullscreen" => "fullscreen1".to_owned(),
        "OutputFullscreen2" => "fullscreen2".to_owned(),
        name => name.to_ascii_lowercase(),
    });
    let output = output.and_then(|name| serde_json::from_value(name.into()).ok());
    let output = output.ok_or(Failed::Bad("badCommand"))?;
    let source = function.value.as_str().unwrap_or_default();
    let source = match source {
        "Output" | "Program" => json!({"type": "program"}),
        "Preview" => json!({"type": "preview"}),
        "MultiView" => json!({"type": "multiView"}),
        "Replay" => json!({"type": "replay"}),
        "Input" => json!({"type": "input", "key": function.input.unwrap_or_default()}),
        mix => {
            let mix = mix
                .strip_prefix("Mix")
                .and_then(|n| n.trim().parse::<u8>().ok());
            let mix = mix.filter(|n| (1..=16).contains(n));
            json!({"type": "mix", "mix": mix.ok_or(Failed::Bad("badValue"))?})
        }
    };
    let source = serde_json::from_value(source).map_err(|_| Failed::Bad("badValue"))?;
    caller.player.set_output(output, source).await?;
    done()
}

// Replay

async fn replay(_: Caller, State(server): State<Server>) -> Answer {
    let view = server.hub.connection.borrow().clone();
    let replay = view.vmix.as_ref().and_then(|v| v.replay.clone());
    to_json(&replay.ok_or(Failed::Problem(Outcome::NoReplay.into()))?)
}

async fn replay_command_get(
    caller: Caller,
    server: State<Server>,
    Query(command): Query<Command>,
) -> Answer {
    run_replay(&caller.player, &server.hub, command).await
}

async fn replay_command(caller: Caller, server: State<Server>, bytes: Bytes) -> Answer {
    run_replay(&caller.player, &server.hub, body(&bytes)?).await
}

/// Giá trị trong địa chỉ web luôn là chữ, nên đổi về đúng kiểu trước. Vài lệnh có giá trị mặc
/// định, để nút Companion chỉ cần tên lệnh.
fn parse_replay(cmd: &str, value: Value, recording: bool) -> Option<ReplayCommand> {
    let cmd = cmd.to_ascii_lowercase();
    let value = match value {
        Value::String(text) => serde_json::from_str(&text).unwrap_or(Value::String(text)),
        Value::Null => match cmd.as_str() {
            "rew" | "ff" => 5.into(),
            "markinout" => 10.into(),
            "rec" => (!recording).into(),
            _ => Value::Null,
        },
        value => value,
    };
    let typed = match (cmd.as_str(), value) {
        ("quad", value) => json!({"cmd": cmd, "value": value}),
        (_, Value::Null) => json!({"cmd": cmd}),
        (_, value) => json!({"cmd": cmd, "value": value}),
    };
    serde_json::from_value(typed).ok()
}

async fn run_replay(player: &Player, hub: &Hub, command: Command) -> Answer {
    let recording = {
        let view = hub.connection.borrow();
        let replay = view.vmix.as_ref().and_then(|v| v.replay.as_ref());
        replay.is_some_and(|replay| replay.recording)
    };
    let command = parse_replay(&command.cmd, command.value, recording);
    player
        .replay(command.ok_or(Failed::Bad("badCommand"))?)
        .await?;
    done()
}

// Camera PTZ

async fn ptz(_: Caller, State(server): State<Server>) -> Answer {
    to_json(&*server.hub.ptz.view())
}

/// Danh sách gọn để làm nút: mã, tên, trạng thái. Không có địa chỉ mạng của camera.
async fn ptz_cameras(_: Caller, State(server): State<Server>) -> Answer {
    let view = server.hub.ptz.view();
    let cameras = view.cameras.iter().map(
        |c| json!({"id": c.id, "name": c.name, "state": c.state, "vmix": c.vmix, "lit": c.lit}),
    );
    Ok(Json(json!({
        "cameras": cameras.collect::<Vec<_>>(),
        "active": view.active,
    })))
}

/// Các input vMix có thể khai báo làm camera.
async fn ptz_vmix(_: Caller, State(server): State<Server>) -> Answer {
    let inputs = camera_inputs(&server.hub.connection.borrow());
    let inputs = inputs
        .into_iter()
        .map(|(key, title)| json!({"key": key, "title": title}));
    Ok(Json(json!({ "inputs": inputs.collect::<Vec<_>>() })))
}

#[derive(Deserialize)]
struct PtzQuery {
    #[serde(default)]
    camera: Option<String>,
}

/// Preset của một camera, hoặc của camera đang chọn.
async fn ptz_favorites(
    _: Caller,
    State(server): State<Server>,
    Query(PtzQuery { camera }): Query<PtzQuery>,
) -> Answer {
    let view = server.hub.ptz.view();
    let wanted = camera.or_else(|| view.active.clone());
    let mut cameras = view.cameras.iter();
    let found = cameras.find(|c| Some(&c.id) == wanted.as_ref());
    let found = found.ok_or(Failed::Problem(Outcome::NoCamera.into()))?;
    Ok(Json(json!({"camera": found.id, "presets": found.presets})))
}

#[derive(Deserialize)]
struct Favorite {
    #[serde(default)]
    camera: Option<String>,
    number: u8,
    /// Lưu vị trí hiện tại thay vì gọi.
    #[serde(default)]
    store: bool,
    #[serde(default)]
    create: bool,
}

async fn ptz_favorite(caller: Caller, State(server): State<Server>, bytes: Bytes) -> Answer {
    let Favorite {
        camera,
        number,
        store,
        create,
    } = body(&bytes)?;
    let command = match store {
        true => PtzCommand::Store { number, create },
        false => PtzCommand::Preset(number),
    };
    let ptz = &server.hub.ptz;
    ptz.command(camera.as_deref(), caller.source, command)
        .await?;
    done()
}

/// Tự bám khuôn mặt của mọi camera. Không có địa chỉ hình.
async fn ptz_tracks(_: Caller, State(server): State<Server>) -> Answer {
    let view = server.hub.ptz.view();
    let cameras = view.cameras.iter();
    let cameras = cameras.map(|c| json!({"camera": c.id, "name": c.name, "track": c.track}));
    Ok(Json(json!({
        "cameras": cameras.collect::<Vec<_>>(),
        "active": view.active,
    })))
}

#[derive(Deserialize)]
struct TrackRequest {
    #[serde(default)]
    camera: Option<String>,
    /// `true`, `false`, hoặc `"toggle"`.
    #[serde(default)]
    on: Value,
    #[serde(flatten)]
    edit: TrackEdit,
}

/// Bật tắt và chỉnh tự bám. Chỉ đổi những mục có trong yêu cầu.
async fn ptz_track(caller: Caller, State(server): State<Server>, bytes: Bytes) -> Answer {
    let TrackRequest { camera, on, edit } = body(&bytes)?;
    let camera = camera.as_deref().filter(|id| !id.is_empty());
    if edit.lost_preset.is_some_and(|n| !(1..=8).contains(&n)) {
        return Err(Failed::Bad("badValue"));
    }
    let on = match on {
        Value::Null if edit == TrackEdit::default() => return Err(Failed::Bad("badValue")),
        Value::Null => None,
        value => Some(track_switch(&value)?),
    };
    let ptz = &server.hub.ptz;
    if edit != TrackEdit::default() {
        ptz.command(camera, caller.source, PtzCommand::TrackEdit(edit))
            .await?;
    }
    if let Some(on) = on {
        ptz.command(camera, caller.source, PtzCommand::Track(on))
            .await?;
    }
    done()
}

/// Bật, tắt, hoặc đảo. Dạng chữ dùng cho yêu cầu GET.
fn track_switch(value: &Value) -> Result<Option<bool>, Failed> {
    match value {
        Value::Bool(on) => Ok(Some(*on)),
        Value::String(text) if text == "true" => Ok(Some(true)),
        Value::String(text) if text == "false" => Ok(Some(false)),
        Value::String(text) if text == "toggle" => Ok(None),
        Value::Null => Ok(None),
        _ => Err(Failed::Bad("badValue")),
    }
}

/// Lệnh cho camera. `move` nhận cả bốn trục, các lệnh hướng nhận `value` là tốc độ 1–100. Tất cả
/// phải gửi lại ít nhất mỗi 300 ms khi còn giữ, nếu không camera tự dừng (BR-36).
#[derive(Deserialize)]
struct PtzRequest {
    #[serde(default)]
    camera: Option<String>,
    cmd: String,
    #[serde(default)]
    value: Value,
    #[serde(default)]
    create: Value,
    #[serde(default)]
    holder: String,
    #[serde(default)]
    seq: Value,
    #[serde(default)]
    pan: Value,
    #[serde(default)]
    tilt: Value,
    #[serde(default)]
    zoom: Value,
    #[serde(default)]
    focus: Value,
}

async fn ptz_command_get(
    caller: Caller,
    server: State<Server>,
    Query(request): Query<PtzRequest>,
) -> Answer {
    run_ptz(&server.hub.ptz, caller.source, request).await
}

async fn ptz_command(caller: Caller, server: State<Server>, bytes: Bytes) -> Answer {
    run_ptz(&server.hub.ptz, caller.source, body(&bytes)?).await
}

async fn run_ptz(ptz: &Ptz, source: Source, request: PtzRequest) -> Answer {
    let camera = request.camera.as_deref().filter(|id| !id.is_empty());
    let cmd = request.cmd.to_ascii_lowercase();
    let bad = || Failed::Bad("badValue");
    let axis = |value: &Value| match value {
        Value::Null => Ok(0.0),
        value => number(value)
            .filter(|n| (-1.0..=1.0).contains(n))
            .map(|n| n as f32)
            .ok_or_else(bad),
    };
    let [none, one] = [0.0, 1.0];
    // `nudge` nhích một nấc rồi tự dừng, `value` là hướng.
    let nudge = cmd == "nudge";
    let cmd = match nudge {
        true => request.value.as_str().ok_or_else(bad)?.to_ascii_lowercase(),
        false => cmd,
    };
    let way = match cmd.as_str() {
        "move" => Some([
            axis(&request.pan)?,
            axis(&request.tilt)?,
            axis(&request.zoom)?,
            axis(&request.focus)?,
        ]),
        "left" => Some([-one, none, none, none]),
        "right" => Some([one, none, none, none]),
        "up" => Some([none, one, none, none]),
        "down" => Some([none, -one, none, none]),
        "upleft" => Some([-one, one, none, none]),
        "upright" => Some([one, one, none, none]),
        "downleft" => Some([-one, -one, none, none]),
        "downright" => Some([one, -one, none, none]),
        "zoomin" => Some([none, none, one, none]),
        "zoomout" => Some([none, none, -one, none]),
        "focusfar" => Some([none, none, none, one]),
        "focusnear" => Some([none, none, none, -one]),
        _ => None,
    };
    if nudge {
        let way = way.filter(|_| cmd != "move").ok_or_else(bad)?;
        ptz.nudge(camera, source, way)?;
        return done();
    }
    if let Some(way) = way {
        let speed = match (&request.value, cmd.as_str()) {
            (Value::Null, _) | (_, "move") => 1.0,
            (value, _) => {
                let speed = number(value).filter(|n| (1.0..=100.0).contains(n));
                speed.ok_or_else(bad)? as f32 / 100.0
            }
        };
        let [pan, tilt, zoom, focus] = way.map(|v| v * speed);
        let seq = match &request.seq {
            Value::Null => None,
            value => Some(number(value).filter(|n| *n >= 0.0).ok_or_else(bad)? as u64),
        };
        let order = PtzMove {
            holder: request.holder.chars().take(64).collect(),
            seq,
            pan,
            tilt,
            zoom,
            focus,
        };
        ptz.hold(camera, source, order)?;
        return done();
    }
    let small = |low: u8, high: u8| {
        let value = number(&request.value).filter(|n| n.fract() == 0.0);
        let value = value.filter(|n| (f64::from(low)..=f64::from(high)).contains(n));
        value.map(|n| n as u8).ok_or_else(bad)
    };
    let command = match cmd.as_str() {
        "stop" => PtzCommand::Stop,
        "home" => PtzCommand::Home,
        "focusauto" => PtzCommand::FocusAuto,
        "preset" => PtzCommand::Preset(small(1, 8)?),
        "store" => PtzCommand::Store {
            number: small(1, 8)?,
            create: matches!(&request.create, Value::Bool(true))
                || matches!(&request.create, Value::String(text) if text == "true"),
        },
        "speed" => PtzCommand::Speed(small(1, 100)?),
        "light" => {
            let light = serde_json::from_value::<CameraLight>(request.value.clone());
            PtzCommand::Light(light.map_err(|_| bad())?)
        }
        "select" => PtzCommand::Select,
        "track" => PtzCommand::Track(track_switch(&request.value)?),
        "camnext" | "camprev" => {
            ptz.step(if cmd == "camnext" { 1 } else { -1 });
            return done();
        }
        _ => return Err(Failed::Bad("badCommand")),
    };
    ptz.command(camera, source, command).await?;
    done()
}

// Ảnh và SSE

async fn thumb(_: Caller, State(server): State<Server>, Path(key): Path<String>) -> Response {
    match server.hub.thumbs.get(&key) {
        Some(picture) => {
            let headers = [
                (header::CONTENT_TYPE, "image/jpeg"),
                // Địa chỉ có số bản ở cuối, đổi khi ảnh đổi.
                (header::CACHE_CONTROL, "private, max-age=86400, immutable"),
            ];
            (headers, picture.to_vec()).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
struct Topics {
    /// `levels` là chỉ đồng hồ mức.
    only: Option<String>,
}

async fn stream(
    _: Caller,
    State(server): State<Server>,
    Query(topics): Query<Topics>,
) -> Result<Response, Failed> {
    let alive = KeepAlive::default();
    if topics.only.as_deref() == Some("levels") {
        let stream = events::level_stream(server.hub.levels.watch(), server.stop);
        return Ok(Sse::new(stream).keep_alive(alive).into_response());
    }
    if *server.hub.devices.borrow() >= MAX_DEVICES {
        return Err(Failed::Busy);
    }
    let stream = events::stream(server.hub.clone(), server.stop);
    Ok(Sse::new(stream).keep_alive(alive).into_response())
}
