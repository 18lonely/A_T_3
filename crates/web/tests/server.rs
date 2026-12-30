//! Máy chủ thật, bộ phát thật và vMix giả lập, tất cả qua loopback.

use std::{
    collections::HashMap,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use app_core::{
    CameraLight, CameraLink, CameraState, Connection, Endpoint, LevelReader, Phase, Player, Ptz,
    PtzCamera, PtzSetup, Scoreboard, ThumbStore, Timing, ViscaWire,
};
use device_sim::{DeviceSim, Ports, Wire};
use domain::{
    AfterCue, Cue, CueItem, EditError, ExtraOverlay, InputRef, ItemBody, Plan, PlanEdit,
    ShowOverlay,
};
use futures_util::StreamExt;
use reqwest::{Client, Method, RequestBuilder, StatusCode};
use serde_json::{Value, json};
use tokio::{
    sync::watch,
    time::{sleep, timeout},
};
use vmix_sim::{Sim, SimOptions};
use web::{Access, Hub, WebError, WebServer};

const KEY: &str = "5e1f0000-0000-4000-8000-0000000000";
const PIN: &str = "482913";

struct Rig {
    sim: Sim,
    _connection: Connection,
    player: Player,
    hub: Arc<Hub>,
    server: Option<WebServer>,
    url: String,
    dir: tempfile::TempDir,
}

fn input(number: u32) -> InputRef {
    InputRef {
        key: format!("{KEY}{number:02x}"),
        number,
        title: format!("Input {number}"),
        ..Default::default()
    }
}

fn command(id: &str, function: &str, number: u32) -> CueItem {
    CueItem {
        id: id.into(),
        ..CueItem::new("", ItemBody::vmix(function, Some(input(number))))
    }
}

fn plan(cues: &[(u32, AfterCue)]) -> Plan {
    let mut plan = Plan::new("Đêm nhạc");
    for (index, (length, after)) in cues.iter().enumerate() {
        let number = index as u32 + 1;
        plan.cues.push(Arc::new(Cue {
            id: format!("c{number}"),
            name: format!("Cue {number}"),
            length: *length,
            after: *after,
            items: vec![command(&format!("nut{number}"), "Cut", number)],
            ..Default::default()
        }));
    }
    plan.overlays.channels = vec![ShowOverlay {
        channel: 2,
        input: input(14),
        active: false,
        mode: Default::default(),
    }];
    // Hai dòng thêm chung kênh 3.
    let extra = |id: &str, number| ExtraOverlay {
        id: id.into(),
        channel: 3,
        input: input(number),
    };
    plan.overlays.extras = vec![extra("a", 14), extra("b", 15)];
    plan
}

async fn rig(options: SimOptions, plan: Plan) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let sim = Sim::start(options).unwrap();
    let connection = Connection::spawn(Timing::default());
    let logs = Some(dir.path().join("logs"));
    let player = Player::spawn(&connection, Duration::from_millis(600), logs);
    connection.connect(Endpoint {
        host: "127.0.0.1".into(),
        http_port: sim.http_port,
        push_port: sim.push_port.unwrap_or(1),
    });
    let mut view = connection.view();
    let ready = view.wait_for(|v| v.phase == Phase::Connected && v.live_tally);
    timeout(Duration::from_secs(8), ready)
        .await
        .unwrap()
        .unwrap();
    player.set_plan(Some(Arc::new(plan)));
    let access = Access::open(dir.path());
    access.set_pin(PIN).unwrap();
    let editor = player.clone();
    let ptz = Ptz::spawn(&player, &connection, None, Duration::from_millis(600));
    let score = Scoreboard::spawn(
        &player,
        &connection,
        Some(dir.path()),
        Duration::from_millis(600),
    );
    let hub = Arc::new(Hub {
        score,
        player: player.clone(),
        ptz,
        connection: connection.view(),
        levels: LevelReader::spawn(&connection, Duration::from_secs(1)),
        thumbs: Arc::<ThumbStore>::default(),
        access: Arc::new(access),
        edit: Arc::new(move |edit: PlanEdit| {
            let plan = editor.plan().ok_or(EditError::CueNotFound)?;
            editor.set_plan(Some(Arc::new(plan.apply(edit)?)));
            Ok(())
        }),
        assets: Box::new(|name| {
            let html = name.ends_with(".html");
            html.then(|| (b"<!doctype html>".to_vec(), "text/html".into()))
        }),
        version: "0.1.0".into(),
        devices: watch::Sender::new(0),
    });
    let server = WebServer::start(hub.clone(), false, 0).unwrap();
    assert!(server.address.ip().is_loopback());
    Rig {
        url: format!("http://127.0.0.1:{}", server.address.port()),
        sim,
        _connection: connection,
        player,
        hub,
        server: Some(server),
        dir,
    }
}

impl Rig {
    fn api(&self, method: Method, path: &str) -> RequestBuilder {
        let url = format!("{}{path}", self.url);
        Client::new().request(method, url).header("X-DP-Pin", PIN)
    }

    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let answer = self
            .api(Method::POST, path)
            .json(&body)
            .send()
            .await
            .unwrap();
        (answer.status(), answer.json().await.unwrap())
    }

    async fn get(&self, path: &str) -> (StatusCode, Value) {
        let answer = self.api(Method::GET, path).send().await.unwrap();
        (answer.status(), answer.json().await.unwrap())
    }

    /// Nhập PIN như máy tính bảng, trả về cookie.
    async fn sign_in(&self) -> String {
        let request = Client::new().post(format!("{}/api/auth", self.url));
        let request = request.header("X-RecMedia", "1").json(&json!({"pin": PIN}));
        let answer = request.send().await.unwrap();
        assert_eq!(answer.status(), StatusCode::OK);
        let cookie = answer.headers()["set-cookie"].to_str().unwrap().to_owned();
        assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
        cookie.split(';').next().unwrap().to_owned()
    }

    fn sent(&self) -> Vec<String> {
        let lines = self.sim.commands().into_iter();
        lines
            .map(|(_, line)| line.replace("Function=", "").replace(KEY, "#"))
            .collect()
    }

    fn log(&self) -> String {
        self.player.close();
        read_all(&self.dir.path().join("logs"))
    }
}

fn read_all(folder: &Path) -> String {
    let files = std::fs::read_dir(folder).unwrap();
    files
        .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
        .collect()
}

/// Đọc các tin SSE từ một luồng đang mở.
struct Events {
    body: std::pin::Pin<Box<dyn futures_util::Stream<Item = reqwest::Result<Vec<u8>>> + Send>>,
    text: Vec<u8>,
}

impl Events {
    async fn open(rig: &Rig, path: &str) -> Self {
        let answer = rig.api(Method::GET, path).send().await.unwrap();
        assert_eq!(answer.status(), StatusCode::OK);
        let body = answer.bytes_stream().map(|chunk| chunk.map(|b| b.to_vec()));
        Self {
            body: Box::pin(body),
            text: Vec::new(),
        }
    }

    /// Tin kế tiếp có loại `name`, `None` khi máy chủ đóng.
    async fn next(&mut self, name: &str) -> Option<Value> {
        loop {
            if let Some(end) = self.text.windows(2).position(|w| w == b"\n\n") {
                let rest = self.text.split_off(end + 2);
                let message = std::mem::replace(&mut self.text, rest);
                let message = String::from_utf8(message).unwrap();
                let field = |key: &str| message.lines().find_map(|l| l.strip_prefix(key));
                if field("event: ") == Some(name) {
                    let value: Value = serde_json::from_str(field("data: ").unwrap()).unwrap();
                    return Some(value["data"].clone());
                }
                continue;
            }
            self.text.extend(self.body.next().await?.ok()?);
        }
    }

    async fn wait(&mut self, name: &str, check: impl Fn(&Value) -> bool) -> Value {
        let found = timeout(Duration::from_secs(8), async {
            loop {
                let value = self.next(name).await.expect("luồng bị đóng");
                if check(&value) {
                    return value;
                }
            }
        });
        found
            .await
            .unwrap_or_else(|_| panic!("không thấy tin {name}"))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_opens_without_the_pin() {
    let rig = rig(SimOptions::default(), plan(&[(60, AfterCue::Continue)])).await;
    let client = Client::new();
    let ask = |method: Method, path: &str| client.request(method, format!("{}{path}", rig.url));
    for path in [
        "/api/version",
        "/api/surface",
        "/api/plan",
        "/api/plan/cmd?cmd=go",
        "/api/mixer",
        "/api/replay",
        "/api/replay/cmd?cmd=live",
        "/api/ptz",
        "/api/ptz/cmd?cmd=left",
        "/api/ptz/favs",
        "/api/ptz/track",
        "/api/ptz/cameras",
        "/api/ptz/vmix",
        "/api/thumb/x",
        "/api/events",
        "/api/events?only=levels",
        "/api/events?pin=0000",
    ] {
        let status = ask(Method::GET, path).send().await.unwrap().status();
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
    }
    for path in [
        "/api/fire",
        "/api/plan/cmd",
        "/api/mixer/set",
        "/api/mixer/fn",
        "/api/replay/cmd",
    ] {
        let status = ask(Method::POST, path)
            .body("{}")
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
    }
    // Trang và thông tin chung thì ai cũng xem được, vì chưa có gì để điều khiển.
    let page = ask(Method::GET, "/").send().await.unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    assert!(
        page.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("default-src 'self'")
    );
    assert!(page.headers().get("access-control-allow-origin").is_none());
    let info: Value = ask(Method::GET, "/api/info")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        (&info["api"], &info["signedIn"]),
        (&json!(1), &json!(false))
    );
    let escape = ask(Method::GET, "/assets/..%2Findex.html")
        .send()
        .await
        .unwrap();
    assert_eq!(escape.status(), StatusCode::NOT_FOUND);

    // Phiên của máy tính bảng xem được mọi thứ, nhưng ra lệnh thì phải có thêm header riêng:
    // trang lạ có mượn được cookie cũng không gửi được header đó.
    let cookie = rig.sign_in().await;
    let status = |request: RequestBuilder| {
        let request = request.header("Cookie", &cookie);
        async { request.send().await.unwrap().status() }
    };
    assert_eq!(status(ask(Method::GET, "/api/plan")).await, StatusCode::OK);
    let go = json!({"cmd": "go"});
    let bare = ask(Method::POST, "/api/plan/cmd").json(&go);
    assert_eq!(status(bare).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        status(ask(Method::GET, "/api/plan/cmd?cmd=go")).await,
        StatusCode::UNAUTHORIZED
    );
    assert!(!rig.player.playing());
    let own = ask(Method::POST, "/api/plan/cmd")
        .header("X-RecMedia", "1")
        .json(&go);
    assert_eq!(status(own).await, StatusCode::OK);
    assert!(rig.player.playing());

    // Sai PIN nhiều lần thì khóa, và nói còn bao lâu.
    let wrong = || {
        let request = ask(Method::POST, "/api/auth").header("X-RecMedia", "1");
        async { request.json(&json!({"pin": "0000"})).send().await.unwrap() }
    };
    for left in (1..5).rev() {
        let answer = wrong().await;
        assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
        let body: Value = answer.json().await.unwrap();
        assert_eq!(body, json!({"error": "badPin", "left": left}));
    }
    let locked = wrong().await;
    assert_eq!(locked.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(locked.json::<Value>().await.unwrap()["error"], "locked");
    // Máy đã đăng nhập từ trước vẫn điều khiển bình thường.
    assert_eq!(status(ask(Method::GET, "/api/plan")).await, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn other_websites_are_turned_away() {
    let rig = rig(SimOptions::default(), plan(&[(60, AfterCue::Continue)])).await;
    let cookie = rig.sign_in().await;
    let go = |name: &str, value: &str| {
        let request = Client::new().post(format!("{}/api/plan/cmd", rig.url));
        // Kể cả khi trang lạ có đủ cookie và header riêng.
        let request = request.header("Cookie", &cookie).header("X-RecMedia", "1");
        let request = request.header(name, value).json(&json!({"cmd": "go"}));
        async { request.send().await.unwrap().status() }
    };
    assert_eq!(
        go("Origin", "http://trang-la.vn").await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(go("Origin", "null").await, StatusCode::FORBIDDEN);
    assert_eq!(
        go("Sec-Fetch-Site", "cross-site").await,
        StatusCode::FORBIDDEN
    );
    // DNS rebinding.
    assert_eq!(go("Host", "trang-la.vn:8570").await, StatusCode::FORBIDDEN);
    assert!(!rig.player.playing());
    let own = rig.url.clone();
    assert_eq!(go("Origin", &own).await, StatusCode::OK);
    // Trình duyệt hỏi trước (preflight) cũng không được trả lời CORS.
    let ask = Client::new().request(Method::OPTIONS, format!("{}/api/plan/cmd", rig.url));
    let answer = ask
        .header("Origin", "http://trang-la.vn")
        .send()
        .await
        .unwrap();
    assert_eq!(answer.status(), StatusCode::FORBIDDEN);
    assert!(
        answer
            .headers()
            .get("access-control-allow-origin")
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn two_tablets_pressing_go_move_one_cue() {
    use AfterCue::*;
    let cues = [(1, WaitGo), (1, WaitGo), (1, WaitGo), (60, Continue)];
    let rig = rig(SimOptions::default(), plan(&cues)).await;
    let mut events = Events::open(&rig, "/api/events").await;
    assert_eq!(
        rig.post("/api/plan/cmd", json!({"cmd": "go"})).await.0,
        StatusCode::OK
    );
    let held = events.wait("playback", |p| p["state"] == "holding").await;
    assert_eq!(held["cue"], "c1");
    // Hai máy cùng thấy cue 1 đang giữ. Máy thứ hai bấm chậm hơn cả cửa sổ chống bấm đúp.
    let press = json!({"cmd": "go", "held": "c1"});
    let (a, b) = tokio::join!(
        rig.post("/api/plan/cmd", press.clone()),
        rig.post("/api/plan/cmd", press.clone())
    );
    assert_eq!((a.0, b.0), (StatusCode::OK, StatusCode::OK));
    let held = events
        .wait("playback", |p| p["state"] == "holding" && p["cue"] != "c1")
        .await;
    assert_eq!(held["cue"], "c2");
    sleep(Duration::from_millis(400)).await;
    rig.post("/api/plan/cmd", press).await;
    assert_eq!(rig.player.view().cue.as_deref(), Some("c2"));
    // Chương trình khác không gửi mã cue: hai lần bấm liền nhau cũng chỉ đi một cue.
    let bare = json!({"cmd": "go"});
    let (a, b) = tokio::join!(
        rig.get("/api/plan/cmd?cmd=go"),
        rig.post("/api/plan/cmd", bare)
    );
    assert_eq!((a.0, b.0), (StatusCode::OK, StatusCode::OK));
    sleep(Duration::from_millis(100)).await;
    assert_eq!(rig.player.view().cue.as_deref(), Some("c3"));
}

#[tokio::test(flavor = "multi_thread")]
async fn ten_tablets_show_the_same_clock() {
    let rig = rig(SimOptions::default(), plan(&[(600, AfterCue::Continue)])).await;
    let mut tablets = Vec::new();
    for _ in 0..10 {
        let mut events = Events::open(&rig, "/api/events").await;
        let surface = events.wait("surface", |_| true).await;
        assert_eq!(surface["surface"]["cues"][0]["items"][0]["id"], "nut1");
        let vmix = events.wait("vmix", |_| true).await;
        assert_eq!(vmix["inputs"].as_array().unwrap().len(), 22);
        tablets.push(events);
    }
    assert_eq!(*rig.hub.devices.borrow(), 10);
    let pressed = Instant::now();
    rig.player.play(None).unwrap();
    let mut worst = 0.0_f64;
    let watching = tablets.into_iter().map(|mut events| {
        let player = rig.player.clone();
        async move {
            events.wait("playback", |p| p["state"] == "running").await;
            let first = pressed.elapsed();
            let mut off = 0.0_f64;
            // Bốn nhịp liền, mỗi nhịp so đồng hồ máy tính bảng với đồng hồ của bộ phát.
            for _ in 0..4 {
                let seen = events.next("playback").await.unwrap();
                let left = seen["remainingMs"].as_f64().unwrap();
                let real = player.view().remaining_ms.unwrap() as f64;
                off = off.max((left - real).abs());
            }
            (first, off, events)
        }
    });
    let mut open = Vec::new();
    for (first, off, events) in futures_util::future::join_all(watching).await {
        assert!(
            first < Duration::from_millis(250),
            "thấy phát sau {first:?}"
        );
        worst = worst.max(off);
        open.push(events);
    }
    println!("lệch nhiều nhất {worst} ms");
    assert!(worst < 250.0, "lệch {worst} ms");

    // Tally tới cả mười máy, và chỉ gửi các input vừa đổi.
    rig.sim.call("Cut", Some("3")).unwrap();
    for events in &mut open {
        let patch = events
            .wait("vmix", |v| v["view"]["vmix"]["program"] == 3)
            .await;
        assert!(patch["inputs"].is_null());
        assert!(patch["changed"].as_array().unwrap().len() <= 4);
    }
    drop(open);
    timeout(Duration::from_secs(3), async {
        while *rig.hub.devices.borrow() > 0 {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("máy đã ngắt thì không còn được đếm");
}

#[tokio::test(flavor = "multi_thread")]
async fn plan_commands_cover_the_table() {
    use AfterCue::*;
    let cues = [(60, Continue), (30, WaitGo), (90, Continue)];
    let rig = rig(SimOptions::default(), plan(&cues)).await;
    let run = async |cmd: &str| rig.get(&format!("/api/plan/cmd?cmd={cmd}")).await.0;
    let status = async || rig.get("/api/plan").await.1;
    let idle = status().await;
    assert_eq!(
        (&idle["playing"], &idle["planDuration"]),
        (&json!(false), &json!(180))
    );
    assert_eq!(
        idle["cues"][1],
        json!({"pos": 2, "id": "c2", "name": "Cue 2", "duration": 30})
    );
    assert_eq!(run("play").await, 200);
    let now = status().await;
    assert_eq!(
        (&now["cueIndex"], &now["cuePos"], &now["nextPos"]),
        (&json!(0), &json!(1), &json!(2))
    );
    assert!((now["cueRemaining"].as_f64().unwrap() - 60.0).abs() < 1.0);
    // Phía trước còn cue Chờ nên chỉ biết là ít nhất.
    assert_eq!(now["planRemainingExact"], false);
    assert!((now["planRemaining"].as_f64().unwrap() - 180.0).abs() < 1.0);

    for (cmd, field, wanted) in [
        ("next", "cuePos", json!(2)),
        ("pause", "paused", json!(true)),
        ("toggle", "paused", json!(false)),
        ("toggle", "paused", json!(true)),
        ("resume", "paused", json!(false)),
        ("waitoff", "waitArmed", json!(false)),
        ("waiton", "waitArmed", json!(true)),
        ("wait", "waitArmed", json!(false)),
        ("prev", "cuePos", json!(1)),
        ("cue&value=3", "cuePos", json!(3)),
        ("stop", "playing", json!(false)),
    ] {
        assert_eq!(run(cmd).await, 200, "{cmd}");
        assert_eq!(status().await[field], wanted, "{cmd}");
    }
    for (cmd, wanted) in [
        ("nhay", 400),
        ("cue", 400),
        ("cue&value=1.5", 400),
        ("cue&value=9", 404),
        ("next", 404),
        ("wait", 400),
    ] {
        assert_eq!(run(cmd).await, wanted, "{cmd}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn extra_overlays_take_turns_on_one_channel() {
    let rig = rig(SimOptions::default(), plan(&[])).await;
    let press = async |id: &str| {
        let body = json!({"buttonId": format!("extra:{id}")});
        assert_eq!(rig.post("/api/fire", body).await.0, 200);
    };
    let shows = async |id: &str, wanted: bool| {
        let wait = async {
            while rig.player.extra_overlay(id).unwrap().1 != wanted {
                sleep(Duration::from_millis(20)).await;
            }
        };
        timeout(Duration::from_secs(5), wait).await.unwrap();
    };
    press("a").await;
    shows("a", true).await;
    press("b").await;
    shows("b", true).await;
    shows("a", false).await;
    press("b").await;
    shows("b", false).await;
    assert_eq!(
        rig.sent(),
        [
            "OverlayInput3In&Input=#0e",
            "OverlayInput3In&Input=#0f",
            "OverlayInput3Out",
        ]
    );
    // Dòng đã xóa thì báo không có, không đoán sang dòng khác.
    for gone in ["extra:c", "extra:"] {
        let status = rig.post("/api/fire", json!({"buttonId": gone})).await.0;
        assert_eq!(status, 404, "{gone}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn buttons_mixer_outputs_and_replay_reach_vmix() {
    let rig = rig(SimOptions::default(), plan(&[(60, AfterCue::Continue)])).await;
    let ok = async |path: &str, body: Value| {
        let (status, answer) = rig.post(path, body.clone()).await;
        assert_eq!(status, 200, "{path} {body} {answer}");
    };
    ok("/api/fire", json!({"buttonId": "nut1"})).await;
    ok("/api/fire", json!({"buttonId": "nut1", "alt": "restart"})).await;
    ok("/api/fire", json!({"buttonId": "ovl:2"})).await;
    ok("/api/fire", json!({"buttonId": "cat:red"})).await;
    ok("/api/mixer/set", json!({"id": "bus:M", "level": 40})).await;
    ok("/api/mixer/fn", json!({"fn": "StartStreaming", "value": 1})).await;
    ok("/api/mixer/fn", json!({"fn": "FadeToBlack"})).await;
    ok(
        "/api/mixer/fn",
        json!({"fn": "SetOutput2", "value": "Mix 3"}),
    )
    .await;
    ok("/api/replay/cmd", json!({"cmd": "cam", "value": 4})).await;
    assert_eq!(rig.get("/api/replay/cmd?cmd=speed&value=50").await.0, 200);
    assert_eq!(rig.get("/api/replay/cmd?cmd=rec").await.0, 200);
    ok(
        "/api/replay/cmd",
        json!({"cmd": "quick", "value": {"camera": 2, "seconds": 5}}),
    )
    .await;
    let mut sent = rig.sent();
    // Fader có luồng gửi riêng nên thứ tự so với lệnh khác không cố định.
    let volume = sent
        .iter()
        .position(|c| c.starts_with("SetMasterVolume"))
        .unwrap();
    assert_eq!(sent.remove(volume), "SetMasterVolume&Value=40");
    assert_eq!(
        sent,
        [
            "Cut&Input=#01",
            "Restart&Input=#01",
            "OverlayInput2In&Input=#0e",
            "SelectCategory&Value=Red",
            "StartStreaming&Value=1",
            "FadeToBlack",
            "SetOutput2&Value=Mix&Mix=3",
            "ReplayCamera4",
            "ReplaySetSpeed&Value=0.5",
            "ReplayStartRecording",
            "ReplayACamera2",
            "ReplayMarkInOutLive&Value=5",
            "ReplayPlayLastEventToOutput&Channel=A",
        ]
    );
    let mixer = rig.get("/api/mixer").await.1;
    assert_eq!(mixer["buses"][0]["id"], "bus:M");
    assert_eq!(rig.get("/api/replay").await.1["recording"], true);

    // Chỉ các hàm trong danh sách cho phép, còn lại bị từ chối.
    for (path, body, wanted) in [
        ("/api/mixer/fn", json!({"fn": "Cut"}), 400),
        (
            "/api/mixer/fn",
            json!({"fn": "ScriptStart", "value": "x"}),
            400,
        ),
        (
            "/api/mixer/fn",
            json!({"fn": "StartStreaming", "value": 7}),
            400,
        ),
        (
            "/api/mixer/fn",
            json!({"fn": "SetOutput1", "value": "Preview"}),
            400,
        ),
        ("/api/mixer/set", json!({"id": "bus:M", "level": 101}), 400),
        ("/api/mixer/set", json!({"id": "bus:M"}), 400),
        ("/api/mixer/set", json!({"id": "bus:G", "level": 1}), 409),
        ("/api/fire", json!({"buttonId": "khong-co"}), 404),
        ("/api/fire", json!({"buttonId": ""}), 404),
        ("/api/fire", json!({"buttonId": "ovl:9"}), 400),
        ("/api/fire", json!({"buttonId": "ovl:3"}), 409),
        ("/api/replay/cmd", json!({"cmd": "xoa"}), 400),
        ("/api/plan/cmd", json!([]), 400),
    ] {
        assert_eq!(
            rig.post(path, body.clone()).await.0,
            wanted,
            "{path} {body}"
        );
    }
    let huge = "x".repeat(20_000);
    let status = rig
        .api(Method::POST, "/api/fire")
        .body(huge)
        .send()
        .await
        .unwrap()
        .status();
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_log_names_the_source_and_never_the_pin() {
    let rig = rig(SimOptions::default(), plan(&[(60, AfterCue::Continue)])).await;
    let cookie = rig.sign_in().await;
    let tablet = Client::new().post(format!("{}/api/fire", rig.url));
    let tablet = tablet.header("Cookie", &cookie).header("X-RecMedia", "1");
    tablet
        .json(&json!({"buttonId": "nut1"}))
        .send()
        .await
        .unwrap();
    rig.post("/api/fire", json!({"buttonId": "cat:Red"})).await;
    rig.get("/api/plan/cmd?cmd=go").await;
    rig.player.stop();
    let _ = Events::open(&rig, &format!("/api/events?pin={PIN}")).await;
    let log = rig.log();
    let source = |text: &str| {
        let line = log
            .lines()
            .find(|l| l.contains(text))
            .unwrap_or_else(|| panic!("{text}: {log}"));
        let line: Value = serde_json::from_str(line).unwrap();
        line["source"].as_str().unwrap().to_owned()
    };
    let seen: HashMap<_, _> = ["\"Cut\"", "SelectCategory", "\"go\"", "\"stop\""]
        .map(|t| (t, source(t)))
        .into();
    assert_eq!(seen["\"Cut\""], "tablet");
    assert_eq!(seen["SelectCategory"], "api");
    assert_eq!(seen["\"go\""], "api");
    assert_eq!(seen["\"stop\""], "app");
    assert!(!log.contains(PIN));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_real_vmix_stays_locked_from_the_network_too() {
    let options = SimOptions {
        pose_as_real: true,
        ..Default::default()
    };
    let rig = rig(options, plan(&[(60, AfterCue::Continue)])).await;
    for (path, body) in [
        ("/api/fire", json!({"buttonId": "nut1"})),
        ("/api/fire", json!({"buttonId": "ovl:2"})),
        ("/api/mixer/set", json!({"id": "bus:M", "level": 10})),
        ("/api/mixer/fn", json!({"fn": "FadeToBlack"})),
        (
            "/api/mixer/fn",
            json!({"fn": "SetOutput2", "value": "Preview"}),
        ),
        ("/api/replay/cmd", json!({"cmd": "live"})),
    ] {
        let (status, answer) = rig.post(path, body).await;
        assert_eq!(status, StatusCode::CONFLICT, "{path}");
        assert_eq!(answer["problem"]["outcome"], "locked", "{path} {answer}");
    }
    // GO chỉ chạy đồng hồ để tập dượt.
    assert_eq!(rig.get("/api/plan/cmd?cmd=go").await.0, 200);
    sleep(Duration::from_millis(300)).await;
    assert_eq!(rig.sent(), [""; 0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_the_server_cuts_everyone_off() {
    let mut rig = rig(SimOptions::default(), plan(&[(60, AfterCue::Continue)])).await;
    let mut events = Events::open(&rig, "/api/events").await;
    let mut levels = Events::open(&rig, "/api/events?only=levels").await;
    let heard = levels.wait("levels", |l| {
        l["inputs"].as_object().is_some_and(|i| !i.is_empty())
    });
    heard.await;
    assert_eq!(
        *rig.hub.devices.borrow(),
        1,
        "luồng đồng hồ mức không phải là một máy nữa"
    );
    let client = Client::new();
    let ask = || client.get(format!("{}/api/info", rig.url)).send();
    assert_eq!(ask().await.unwrap().status(), 200);
    rig.server.take().unwrap().close().await;
    let closed = timeout(Duration::from_secs(3), async {
        while events.next("playback").await.is_some() {}
        while levels.next("levels").await.is_some() {}
    });
    closed.await.expect("luồng phải kết thúc");
    // Kết nối giữ sẵn từ trước cũng không dùng tiếp được.
    let after = ask().await.map(|answer| answer.status());
    assert!(after.is_err() || after.unwrap() == StatusCode::SERVICE_UNAVAILABLE);

    // Mở lại được đúng cổng đó, còn khi có người giữ cổng thì báo đúng lỗi.
    let port = rig.url.rsplit(':').next().unwrap().parse().unwrap();
    let again = WebServer::start(rig.hub.clone(), false, port);
    let _server = again.unwrap_or_else(|e| panic!("cổng phải được trả lại: {e:?}"));
    let busy = WebServer::start(rig.hub.clone(), false, port).err();
    assert_eq!(busy, Some(WebError::PortBusy));
}

/// Hai camera giả lập: một VISCA qua TCP, một qua vMix.
async fn cameras(rig: &Rig) -> DeviceSim {
    let devices = DeviceSim::start(Ports::default()).unwrap();
    let camera = |id: &str, link| PtzCamera {
        id: id.into(),
        name: format!("Cam {id}"),
        link,
        speed: 100,
        presets: Vec::new(),
        light: CameraLight::Off,
        tally_input: None,
        green: false,
        track: Default::default(),
    };
    let visca = CameraLink::Visca {
        wire: ViscaWire::Tcp,
        host: "127.0.0.1".into(),
        port: devices.ports.tcp,
        address: 1,
        first_preset: 1,
    };
    let vmix = CameraLink::Vmix {
        input: Some(input(3)),
    };
    let cameras = vec![camera("a", visca), camera("b", vmix)];
    rig.hub.ptz.set_setup(PtzSetup { cameras });
    let mut view = rig.hub.ptz.changes();
    let ready = view.wait_for(|v| v.cameras.iter().all(|c| c.state == CameraState::Ready));
    timeout(Duration::from_secs(5), ready)
        .await
        .unwrap()
        .unwrap();
    devices
}

#[tokio::test(flavor = "multi_thread")]
async fn camera_commands_cover_the_table() {
    let rig = rig(SimOptions::default(), plan(&[])).await;
    let devices = cameras(&rig).await;
    let (status, view) = rig.get("/api/ptz").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["cameras"][1]["name"], "Cam b");
    assert_eq!(view["active"], "a");
    assert!(!view.to_string().contains("127.0.0.1"), "lộ địa chỉ camera");
    let (_, inputs) = rig.get("/api/ptz/vmix").await;
    assert_eq!(inputs["inputs"].as_array().unwrap().len(), 5);

    let ask = |body: Value| rig.post("/api/ptz/cmd", body);
    // Mỗi hướng gửi đúng gói. Camera "b" đi qua vMix.
    for (cmd, value, wanted) in [
        ("left", 50, "81 01 06 01 0C 01 01 03 FF"),
        ("upright", 100, "81 01 06 01 18 14 02 01 FF"),
        ("zoomout", 100, "81 01 04 07 37 FF"),
        ("stop", 0, "81 01 04 07 00 FF"),
        ("home", 0, "81 01 06 04 FF"),
        ("preset", 3, "81 01 04 3F 02 03 FF"),
        ("store", 8, "81 01 04 3F 01 08 FF"),
        ("focusauto", 0, "81 01 04 38 02 FF"),
    ] {
        let (status, answer) = ask(json!({"camera": "a", "cmd": cmd, "value": value})).await;
        assert_eq!(status, StatusCode::OK, "{cmd}: {answer}");
        let seen = async {
            while !devices.hex("tcp").iter().any(|line| line == wanted) {
                sleep(Duration::from_millis(5)).await;
            }
        };
        let seen = timeout(Duration::from_secs(3), seen).await;
        assert!(seen.is_ok(), "{cmd}: {:?}", devices.hex("tcp"));
    }
    let (status, _) = rig.get("/api/ptz/cmd?camera=b&cmd=home").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rig.sent().last().unwrap(), "PTZHome&Input=#03");
    let (status, answer) = ask(json!({"camera": "b", "cmd": "store", "value": 1})).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(answer["problem"]["outcome"], "willCreateInput");
    let (_, favorites) = rig.get("/api/ptz/favs?camera=b").await;
    assert_eq!(favorites["presets"][0]["saved"], false);
    let body = json!({"camera": "a", "number": 2});
    assert_eq!(rig.post("/api/ptz/favs", body).await.0, StatusCode::OK);

    assert_eq!(ask(json!({"cmd": "camnext"})).await.0, StatusCode::OK);
    assert_eq!(rig.get("/api/ptz/cameras").await.1["active"], "b");
    for (body, wanted) in [
        (json!({"cmd": "bay"}), StatusCode::BAD_REQUEST),
        (
            json!({"cmd": "preset", "value": 9}),
            StatusCode::BAD_REQUEST,
        ),
        (json!({"cmd": "move", "pan": 2}), StatusCode::BAD_REQUEST),
        (json!({"cmd": "left", "value": 0}), StatusCode::BAD_REQUEST),
        (json!({"cmd": "home", "camera": "x"}), StatusCode::CONFLICT),
    ] {
        assert_eq!(ask(body.clone()).await.0, wanted, "{body}");
    }
}

/// Máy tính bảng đang giữ nút thì rớt mạng: không còn yêu cầu nào tới, camera phải dừng trong
/// 500 ms (BR-36), và nhật ký nói rõ vì sao.
#[tokio::test(flavor = "multi_thread")]
async fn a_tablet_that_drops_out_stops_the_camera() {
    let rig = rig(SimOptions::default(), plan(&[])).await;
    let devices = cameras(&rig).await;
    let cookie = rig.sign_in().await;
    let client = Client::new();
    let mut events = Events::open(&rig, "/api/events").await;
    events
        .wait("ptz", |v| v["cameras"][0]["moving"] == false)
        .await;
    let moving = || devices.camera(Wire::Tcp, |c| c.moving());
    let mut last = Instant::now();
    for seq in 1..=6 {
        let request = client
            .post(format!("{}/api/ptz/cmd", rig.url))
            .header("Cookie", &cookie)
            .header("X-RecMedia", "1")
            .json(&json!({"camera": "a", "cmd": "move", "holder": "ipad", "seq": seq, "pan": 1}));
        assert_eq!(request.send().await.unwrap().status(), StatusCode::OK);
        last = Instant::now();
        sleep(Duration::from_millis(120)).await;
        assert!(seq < 2 || moving());
    }
    events
        .wait("ptz", |v| v["cameras"][0]["moving"] == true)
        .await;
    while moving() {
        assert!(last.elapsed() < Duration::from_secs(2));
        sleep(Duration::from_millis(1)).await;
    }
    let took = last.elapsed();
    println!("dừng sau {took:?}");
    assert!(took < Duration::from_millis(500), "{took:?}");
    sleep(Duration::from_millis(100)).await;
    let log = rig.log();
    let line = log.lines().find(|l| l.contains("PTZMove")).unwrap();
    assert!(
        line.contains("\"tablet\"") && line.contains("letGo"),
        "{line}"
    );
}

/// Ai cũng mở được, không cần PIN.
async fn public(rig: &Rig, path: &str) -> (StatusCode, String, String) {
    let url = format!("{}{path}", rig.url);
    let answer = Client::new().get(url).send().await.unwrap();
    let kind = answer.headers().get("content-type");
    let kind = kind.map_or("", |k| k.to_str().unwrap()).to_owned();
    (
        answer.status(),
        kind,
        answer.text().await.unwrap_or_default(),
    )
}

/// Chuỗi có đủ mọi thứ dễ làm hỏng HTML, XML, JSON và tham số của vMix.
const NASTY: &str = "</script><img src=x onerror=alert(1)> \"A\" & 'B' ]]> {{x}} $(y)";

#[tokio::test(flavor = "multi_thread")]
async fn score_and_ticker_commands_cover_the_table() {
    let rig = rig(SimOptions::default(), plan(&[(60, AfterCue::Continue)])).await;
    let mut events = Events::open(&rig, "/api/events").await;
    let first = events.wait("score", |_| true).await;
    assert_eq!(first["game"]["score"], json!([0, 0]));
    assert_eq!(
        rig.post(
            "/api/score",
            json!({"type": "sport", "sport": "basketball"})
        )
        .await
        .0,
        200
    );
    let name = json!({"type": "team", "side": "home", "name": "Sông Lam", "code": "SLA"});
    assert_eq!(rig.post("/api/score", name).await.0, 200);
    for (path, status) in [
        ("cmd=add&side=home&value=3", 200),
        ("cmd=add&side=away&value=2", 200),
        ("cmd=foul&side=away", 200),
        ("cmd=start", 200),
        ("cmd=add&side=home&value=4", 400),
        ("cmd=throw&side=home&value=60", 400),
        ("cmd=bay", 400),
        ("cmd=add&side=giua", 400),
    ] {
        let (got, answer) = rig.get(&format!("/api/score/cmd?{path}")).await;
        assert_eq!(got.as_u16(), status, "{path} {answer}");
    }
    let (_, answer) = rig.post("/api/score/cmd", json!({"cmd": "ball"})).await;
    assert_eq!(answer, json!({"error": "score", "reason": "notThisSport"}));
    let view = events
        .wait("score", |s| {
            // Các thay đổi liền nhau được gộp lại, nên hỏi một lần cho cả hai.
            s["game"]["score"] == json!([3, 2]) && s["clock"]["running"] == true
        })
        .await;
    assert_eq!(view["teams"][0]["name"], "Sông Lam");
    assert!(view["clock"]["shownMs"].as_i64().unwrap() <= 600_000);
    assert_eq!(
        rig.post("/api/score/cmd", json!({"cmd": "undo"})).await.0,
        200
    );
    assert_eq!(
        rig.post("/api/score/cmd", json!({"cmd": "undo"})).await.0,
        200
    );
    assert_eq!(
        rig.get("/api/score").await.1["game"]["score"],
        json!([3, 0])
    );

    // Title: chọn input, tự ánh xạ, gửi lại.
    let (_, titles) = rig.get("/api/score/titles").await;
    assert!(
        titles["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["input"]["number"] == 15)
    );
    let add = json!({"type": "add", "input": {"key": input(15).key}});
    assert_eq!(rig.post("/api/score/titles", add).await.0, 200);
    let shown = events.wait("titles", |t| {
        t["titles"].as_array().is_some_and(|l| l.len() == 1)
    });
    assert_eq!(
        shown.await["titles"][0]["target"]["map"]["homeScore"],
        "HomeScore.Text"
    );
    let sent = |text: &str| rig.sent().iter().filter(|line| line.contains(text)).count();
    let wait = async |text: &str, count: usize| {
        for _ in 0..300 {
            if sent(text) >= count {
                return;
            }
            sleep(Duration::from_millis(10)).await;
        }
        panic!("{text}: {} lần, chờ {count}", sent(text));
    };
    wait("SelectedName=HomeScore.Text&Value=3", 1).await;
    assert_eq!(
        rig.post("/api/score/titles", json!({"resend": true}))
            .await
            .0,
        200
    );
    wait("SelectedName=HomeScore.Text&Value=3", 2).await;
    let gone = json!({"type": "remove", "id": "khác"});
    assert_eq!(rig.post("/api/score/titles", gone).await.0, 409);

    // Ticker.
    for body in [
        json!({"cmd": "add", "text": "Tin một"}),
        json!({"cmd": "add", "text": "Tin hai"}),
        json!({"cmd": "score", "on": true}),
        json!({"cmd": "mode", "mode": "flip"}),
    ] {
        assert_eq!(rig.post("/api/ticker/cmd", body).await.0, 200);
    }
    let (_, ticker) = rig.get("/api/ticker").await;
    let id = ticker["ticker"]["items"][1]["id"].as_str().unwrap();
    let lines = &ticker["lines"];
    assert_eq!(
        lines,
        &json!(["Sông Lam 3–0 Đội B · Hiệp 1", "Tin một", "Tin hai"])
    );
    let up = format!("/api/ticker/cmd?cmd=move&id={id}&to=0");
    assert_eq!(rig.get(&up).await.0, 200);
    let off = json!({"cmd": "show", "id": id, "on": false});
    assert_eq!(rig.post("/api/ticker/cmd", off).await.0, 200);
    events
        .wait("ticker", |t| t["lines"].as_array().unwrap().len() == 2)
        .await;
    let missing = json!({"cmd": "remove", "id": "khác"});
    let (status, answer) = rig.post("/api/ticker/cmd", missing).await;
    assert_eq!(
        (status.as_u16(), &answer["reason"]),
        (409, &json!("missing"))
    );
    let title = json!({"title": {"input": {"key": input(16).key}, "name": "Message.Text"}});
    assert_eq!(rig.post("/api/ticker", title).await.0, 200);
    wait("SelectedName=Message.Text", 1).await;
    assert_eq!(rig.post("/api/ticker", json!({"title": null})).await.0, 200);
}

/// Đồ họa mở không cần PIN: chỉ đọc, chỉ có tỷ số và ticker, và không làm hỏng trang nhận.
#[tokio::test(flavor = "multi_thread")]
async fn public_pages_only_show_the_score_and_the_ticker() {
    let rig = rig(SimOptions::default(), plan(&[(60, AfterCue::Continue)])).await;
    let name = json!({"type": "team", "side": "home", "name": NASTY, "color": "#ABCDEF"});
    assert_eq!(rig.post("/api/score", name).await.0, 200);
    for (text, on) in [(NASTY, true), ("Tin chưa được đưa", false)] {
        rig.post("/api/ticker/cmd", json!({"cmd": "add", "text": text}))
            .await;
        let (_, view) = rig.get("/api/ticker").await;
        let items = view["ticker"]["items"].as_array().unwrap();
        let id = items.last().unwrap()["id"].clone();
        rig.post(
            "/api/ticker/cmd",
            json!({"cmd": "show", "id": id, "on": on}),
        )
        .await;
    }
    rig.post("/api/score/cmd", json!({"cmd": "add", "side": "home"}))
        .await;
    // Tên đội bị cắt ở 40 ký tự, nhưng phần còn lại vẫn đủ độc.
    let short: String = NASTY.chars().take(40).collect();
    let short = short.trim();

    let (status, kind, text) = public(&rig, "/score/state").await;
    assert_eq!((status.as_u16(), kind.as_str()), (200, "application/json"));
    let state: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        (&state["teams"][0]["name"], &state["undo"]),
        (&json!(short), &Value::Null)
    );
    let (_, _, text) = public(&rig, "/score/data").await;
    let rows: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        (&rows[0]["homeName"], &rows[0]["homeScore"]),
        (&json!(short), &json!("1"))
    );
    let mut all = text;
    let (_, _, text) = public(&rig, "/ticker/data").await;
    let rows: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(rows, json!([{"number": 1, "text": NASTY}]));
    all += &text;
    let (_, _, text) = public(&rig, "/ticker/state").await;
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap()["lines"],
        json!([NASTY])
    );
    all += &text;

    let (status, kind, feed) = public(&rig, "/ticker/feed.rss").await;
    assert_eq!(
        (status.as_u16(), kind.starts_with("application/rss+xml")),
        (200, true)
    );
    assert!(
        !feed.contains("<img") && !feed.contains("]]>") && !feed.contains("</script"),
        "{feed}"
    );
    let doc = roxmltree::Document::parse(&feed).unwrap();
    let titles = doc.descendants().filter(|n| n.has_tag_name("item"));
    let titles: Vec<_> = titles
        .map(|item| {
            item.children()
                .find(|n| n.has_tag_name("title"))
                .unwrap()
                .text()
                .unwrap()
        })
        .collect();
    assert_eq!(titles, [NASTY]);
    all += &feed;
    for secret in [
        "Tin chưa được đưa",
        "Đêm nhạc",
        "Cue 1",
        "Input",
        PIN,
        "argon2",
    ] {
        assert!(!all.contains(secret), "lộ {secret}");
    }

    let (status, kind, _) = public(&rig, "/score/color/2563eb.png").await;
    assert_eq!((status.as_u16(), kind.as_str()), (200, "image/png"));
    for path in [
        "/score/color/2563eb",
        "/score/color/zzzzzz.png",
        "/score/color/+12345.png",
        "/score/color/..%2f..%2fweb-access.json",
        "/score/logo/home.png",
        "/score/logo/..%2f..%2fweb-access.json",
        "/score/logo/web-access.json",
        "/score/khac",
    ] {
        assert_eq!(public(&rig, path).await.0, 404, "{path}");
    }
    for path in ["/score/overlay", "/ticker/overlay"] {
        let (status, kind, _) = public(&rig, path).await;
        assert_eq!(
            (status.as_u16(), kind.as_str()),
            (200, "text/html"),
            "{path}"
        );
    }
    // Không có cách nào ghi qua các đường dẫn này, và lệnh thì vẫn cần PIN.
    let client = Client::new();
    for path in [
        "/score/state",
        "/score/data",
        "/ticker/state",
        "/ticker/data",
    ] {
        let post = client.post(format!("{}{path}", rig.url)).body("{}").send();
        assert_eq!(post.await.unwrap().status(), 405, "{path}");
    }
    for path in [
        "/api/score",
        "/api/score/cmd?cmd=undo",
        "/api/score/titles",
        "/api/ticker",
        "/api/ticker/cmd?cmd=add&text=x",
        "/api/plan/img/go.png",
    ] {
        assert_eq!(public(&rig, path).await.0, 401, "{path}");
    }
    // Trang lạ và DNS rebinding cũng bị chặn như mọi đường dẫn khác.
    for (header, value) in [
        ("Host", "trang-la.vn"),
        ("Origin", "http://trang-la.vn"),
        ("Sec-Fetch-Site", "cross-site"),
    ] {
        for path in ["/score/state", "/ticker/feed.rss", "/score/overlay"] {
            let ask = client
                .get(format!("{}{path}", rig.url))
                .header(header, value)
                .send();
            assert_eq!(ask.await.unwrap().status(), 403, "{header} {path}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn companion_signs_in_with_basic_and_gets_live_pictures() {
    let show = plan(&[(8, AfterCue::WaitGo), (90, AfterCue::Continue)]);
    let rig = rig(SimOptions::default(), show).await;
    let client = Client::new();
    let ask = |path: &str, name: &str, pin: &str| {
        let url = format!("{}{path}", rig.url);
        client.get(url).basic_auth(name, Some(pin)).send()
    };
    assert_eq!(
        ask("/api/plan", "companion", PIN).await.unwrap().status(),
        200
    );
    let wrong = ask("/api/plan", "companion", "0000").await.unwrap();
    assert_eq!(wrong.status(), 401);
    // Mời đăng nhập kiểu này thì trình duyệt sẽ nhớ PIN và tự gửi cho trang lạ.
    assert!(!wrong.headers().contains_key("www-authenticate"));
    assert_eq!(
        ask("/api/plan/cmd?cmd=waitoff", "khac", PIN)
            .await
            .unwrap()
            .status(),
        400
    );

    let picture = async |name: &str| {
        let answer = ask(&format!("/api/plan/img/{name}"), "companion", PIN)
            .await
            .unwrap();
        assert_eq!(answer.status(), 200, "{name}");
        assert_eq!(answer.headers()["content-type"], "image/png");
        let bytes = answer.bytes().await.unwrap();
        let picture = image::load_from_memory(&bytes).unwrap().into_rgb8();
        assert_eq!(picture.dimensions(), (144, 144));
        picture
    };
    let corner = async |name: &str| picture(name).await.get_pixel(1, 1).0;
    let [plain, quiet, live, ready] = [[23, 27, 34], [14, 17, 22], [200, 30, 30], [21, 128, 61]];
    for name in [
        "go",
        "play",
        "current",
        "next",
        "remaining",
        "rec",
        "stream",
        "ext",
        "ftb",
        "multicorder",
        "fullscreen",
        "replayrec",
        "cam",
        "ovl1",
        "ovl8",
        "extra-a",
    ] {
        picture(&format!("{name}.png")).await;
    }
    for bad in ["go", "ovl9.png", "extra-c.png", "extra-.png", "khac.png"] {
        assert_eq!(
            ask(&format!("/api/plan/img/{bad}"), "companion", PIN)
                .await
                .unwrap()
                .status(),
            404
        );
    }
    assert_eq!(corner("remaining.png").await, quiet);
    assert_eq!(
        ask("/api/plan/cmd?cmd=go", "companion", PIN)
            .await
            .unwrap()
            .status(),
        200
    );
    sleep(Duration::from_millis(300)).await;
    // Cue dài 8 giây: ngưỡng 5 giây thì chưa đỏ, ngưỡng mặc định 10 giây thì đỏ.
    assert_eq!(corner("remaining.png?warn=5").await, plain);
    assert_eq!(corner("remaining.png").await, live);
    assert_eq!(
        corner("remaining.png?warn=1").await,
        plain,
        "dưới 5 thì lấy 5"
    );
    assert_ne!(picture("current.png").await, picture("next.png").await);
    sleep(Duration::from_millis(3500)).await;
    assert_eq!(corner("remaining.png?warn=5").await, live);
    let holding = async {
        while rig.get("/api/plan").await.1["holding"] != true {
            sleep(Duration::from_millis(50)).await;
        }
    };
    timeout(Duration::from_secs(8), holding).await.unwrap();
    assert_eq!(
        (corner("go.png").await, corner("remaining.png").await),
        (ready, live)
    );
    // Kênh overlay 1 của show mẫu đang có logo.
    assert_eq!(
        (corner("ovl1.png").await, corner("ovl2.png").await),
        (live, plain)
    );
    rig.player.close();
    let log = rig.log();
    let go = log.lines().find(|line| line.contains("\"go\"")).unwrap();
    assert!(go.contains("companion"), "{go}");
}

fn stop_after(stop: &'static str) -> impl Fn(&str) -> bool {
    move |hex| hex == stop
}

/// Nút trên Companion: nhích một nấc rồi tự dừng, không ai phải báo thả.
#[tokio::test(flavor = "multi_thread")]
async fn a_nudge_always_stops_by_itself() {
    let rig = rig(SimOptions::default(), plan(&[])).await;
    let devices = cameras(&rig).await;
    let moving = || rig.hub.ptz.view().cameras[0].moving;
    let nudge = |way: &str| rig.post("/api/ptz/cmd", json!({"cmd": "nudge", "value": way}));
    let stop = "81 01 06 01 01 01 03 03 FF";
    let stops = || {
        devices
            .hex("tcp")
            .iter()
            .filter(|line| *line == stop)
            .count()
    };
    let settled = async || {
        for _ in 0..200 {
            if moving() {
                break;
            }
            sleep(Duration::from_millis(5)).await;
        }
        while moving() {
            sleep(Duration::from_millis(5)).await;
        }
    };
    assert_eq!(nudge("left").await.0, 200);
    timeout(Duration::from_secs(3), settled()).await.unwrap();
    // Đo ở phía camera: từ gói quay tới gói dừng.
    let seen = devices.seen();
    let at = |check: &dyn Fn(&str) -> bool| {
        let packet = seen.iter().find(|p| p.device == "tcp" && check(&p.hex()));
        packet.unwrap().at
    };
    let turned = at(&stop_after(stop)) - at(&|hex| hex.starts_with("81 01 06 01") && hex != stop);
    let range = Duration::from_millis(200)..Duration::from_millis(500);
    assert!(range.contains(&turned), "{turned:?}");
    assert_eq!(stops(), 1, "{:?}", devices.hex("tcp"));
    // Xoay núm liên tục: camera chạy liền một mạch, chỉ dừng sau nấc cuối.
    for _ in 0..8 {
        assert_eq!(nudge("left").await.0, 200);
        sleep(Duration::from_millis(100)).await;
        assert!(moving());
    }
    sleep(Duration::from_millis(500)).await;
    assert!(!moving());
    assert_eq!(stops(), 2, "{:?}", devices.hex("tcp"));
    for bad in ["move", "stop", "home", "", "bay"] {
        assert_eq!(nudge(bad).await.0, 400, "{bad}");
    }
    assert_eq!(
        rig.post("/api/ptz/cmd", json!({"cmd": "nudge"})).await.0,
        400
    );
    // Dừng rồi bấm nhích ngay: lần bấm mới vẫn phải chạy, dù tay của lần trước chưa kịp thả.
    while moving() {
        sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(nudge("left").await.0, 200);
    assert_eq!(
        rig.post("/api/ptz/cmd", json!({"cmd": "stop"})).await.0,
        200
    );
    let left = || {
        devices
            .hex("tcp")
            .iter()
            .filter(|hex| hex.ends_with("01 03 FF"))
            .count()
    };
    let before = left();
    assert_eq!(nudge("left").await.0, 200);
    timeout(Duration::from_secs(1), async {
        while left() == before {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn encoder_steps_and_toggles_never_lose_a_turn() {
    let rig = rig(SimOptions::default(), plan(&[])).await;
    let step = |by: i32| rig.post("/api/mixer/set", json!({"id": "bus:M", "step": by}));
    // Mười nấc tới cùng lúc phải thành đúng mười nấc.
    let turns = futures_util::future::join_all((0..10).map(|_| step(-2))).await;
    assert!(turns.iter().all(|(status, _)| *status == 200));
    let settled = async {
        while rig.get("/api/mixer").await.1["buses"][0]["volume"] != 80 {
            sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(Duration::from_secs(5), settled)
        .await
        .expect("Master phải về 80");
    assert_eq!(
        rig.post("/api/mixer/set", json!({"id": "bus:M", "step": 500}))
            .await
            .0,
        400
    );
    for name in [
        "StartStopRecording",
        "StartStopExternal",
        "StartStopMultiCorder",
        "Fullscreen",
        "StartStopStreaming",
    ] {
        assert_eq!(
            rig.post("/api/mixer/fn", json!({"fn": name})).await.0,
            200,
            "{name}"
        );
    }
    let sent = rig.sent().join("\n");
    for wanted in [
        "StartRecording",
        "StartExternal",
        "StartMultiCorder",
        "FullscreenOn",
        "StartStreaming",
    ] {
        assert!(sent.contains(wanted), "{wanted}: {sent}");
    }
    assert!(!sent.contains("StartStop"), "{sent}");
    assert_eq!(
        rig.post("/api/mixer/fn", json!({"fn": "StartStopRecording"}))
            .await
            .0,
        200
    );
    assert!(rig.sent().join("\n").contains("StopRecording"));
}

/// `/api/ptz/track`: bật, tắt, chỉnh. Địa chỉ hình và mật khẩu của nó không ra khỏi app.
#[tokio::test(flavor = "multi_thread")]
async fn face_tracking_over_the_api() {
    let rig = rig(SimOptions::default(), plan(&[])).await;
    let devices = cameras(&rig).await;
    let track = |id: usize| rig.hub.ptz.view().cameras[id].track;
    let ask = |body: Value| rig.post("/api/ptz/track", body);
    // Chưa khai địa chỉ hình.
    let (status, answer) = ask(json!({"camera": "a", "on": true})).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(answer["problem"]["outcome"], "noPicture");
    let mut setup = rig.hub.ptz.setup();
    let url = devices.picture_url(Wire::Tcp);
    setup.cameras[0].track.picture = url.replace("//", "//quay:s3cr3t@");
    rig.hub.ptz.set_setup(setup);

    for (body, wanted) in [
        (json!({"on": true}), true),
        (json!({"on": "toggle"}), false),
        (json!({"camera": "a", "on": "toggle"}), true),
        (json!({"camera": "a", "on": false}), false),
        (json!({"camera": "a", "on": false}), false),
        (
            json!({"camera": "", "on": true, "onAir": "still", "lost": "preset"}),
            true,
        ),
        // Chỉ chỉnh thì không đổi bật tắt.
        (json!({"camera": "a", "lostPreset": 5}), true),
    ] {
        let (status, answer) = ask(body.clone()).await;
        assert_eq!(status, StatusCode::OK, "{body}: {answer}");
        assert_eq!(track(0).on, wanted, "{body}");
    }
    let (status, answer) = rig.get("/api/ptz/track").await;
    assert_eq!(status, StatusCode::OK);
    let own = &answer["cameras"][0]["track"];
    assert_eq!(
        (&own["onAir"], &own["lost"], &own["lostPreset"]),
        (&json!("still"), &json!("preset"), &json!(5))
    );
    for body in [
        json!({}),
        json!({"camera": "a"}),
        json!({"on": 3}),
        json!({"on": "co"}),
        json!({"lostPreset": 9}),
        json!({"onAir": "nhanh"}),
    ] {
        assert_eq!(ask(body.clone()).await.0, StatusCode::BAD_REQUEST, "{body}");
    }
    assert_eq!(
        rig.get("/api/ptz/cmd?camera=a&cmd=track&value=false")
            .await
            .0,
        StatusCode::OK
    );
    assert!(!track(0).on);
    for path in [
        "/api/ptz",
        "/api/ptz/track",
        "/api/ptz/cameras",
        "/api/surface",
    ] {
        let text = rig.get(path).await.1.to_string();
        assert!(
            !text.contains("s3cr3t") && !text.contains("_picture"),
            "{path}: {text}"
        );
    }
    assert!(!rig.log().contains("s3cr3t"));
}
