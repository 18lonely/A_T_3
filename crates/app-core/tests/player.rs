//! Phát chương trình và tự chụp ảnh, chạy với vMix giả lập qua mạng loopback.

use std::{path::Path, sync::Arc, time::Duration};

use app_core::{
    AllowError, Connection, Endpoint, Gate, MockInfo, Outcome, Phase, PlayError, PlaybackView,
    Player, RealVmix, Sending, Snapshots, State, ThumbReader, ThumbSource, ThumbStore, ThumbTiming,
    Timing,
};
use domain::{
    AfterCue, Bus, Cue, CueItem, CueOverlay, HttpMethod, InputRef, ItemBody, OverlayMode, Plan,
    ShowOverlay, VolumeFade,
};
use tokio::time::{Instant, sleep, timeout};
use vmix::{Input, PlayState};
use vmix_sim::{Sim, SimOptions};

const KEY: &str = "5e1f0000-0000-4000-8000-00000000000";

struct Rig {
    connection: Connection,
    player: Player,
}

fn endpoint(sim: &Sim) -> Endpoint {
    Endpoint {
        host: "127.0.0.1".into(),
        http_port: sim.http_port,
        push_port: sim.push_port.unwrap_or(1),
    }
}

async fn rig(sim: &Sim, logs: Option<&Path>) -> Rig {
    let connection = Connection::spawn(Timing {
        first_retry: Duration::from_millis(50),
        retry: Duration::from_millis(100),
        ..Default::default()
    });
    let logs = logs.map(Into::into);
    let player = Player::spawn(&connection, Duration::from_millis(600), logs);
    connection.connect(endpoint(sim));
    wait_phase(&connection, Phase::Connected).await;
    Rig { connection, player }
}

async fn wait_phase(connection: &Connection, phase: Phase) {
    let mut view = connection.view();
    let wait = view.wait_for(|v| v.phase == phase);
    timeout(Duration::from_secs(8), wait)
        .await
        .unwrap()
        .unwrap();
}

async fn wait_for(player: &Player, check: impl Fn(&PlaybackView) -> bool) -> PlaybackView {
    let mut changes = player.changes();
    let result = timeout(Duration::from_secs(8), async {
        loop {
            let view = player.view();
            if check(&view) {
                return view;
            }
            changes.changed().await.unwrap();
        }
    })
    .await;
    result.unwrap_or_else(|_| panic!("hiện tại {:?}", player.view()))
}

fn sim() -> Sim {
    Sim::start(SimOptions::default()).unwrap()
}

fn command(function: &str, input: u32, hold: Option<u64>) -> CueItem {
    let input = InputRef {
        key: format!("{KEY}{input}"),
        number: input,
        ..Default::default()
    };
    let mut body = ItemBody::vmix(function, Some(input));
    if let ItemBody::Vmix { hold_ms, .. } = &mut body {
        *hold_ms = hold;
    }
    CueItem::new("", body)
}

fn web(url: String) -> CueItem {
    let body = ItemBody::Http {
        method: HttpMethod::Post,
        url,
        content_type: "text/plain".into(),
        body: "x".into(),
    };
    CueItem::new("", body)
}

fn plan(cues: Vec<(u32, AfterCue, Vec<CueItem>)>) -> Arc<Plan> {
    let mut plan = Plan::new("Thử");
    for (index, (length, after, items)) in cues.into_iter().enumerate() {
        plan.cues.push(Arc::new(Cue {
            id: (index + 1).to_string(),
            name: format!("Cue {}", index + 1),
            length,
            after,
            items,
            ..Default::default()
        }));
    }
    Arc::new(plan)
}

fn sent(sim: &Sim) -> Vec<String> {
    let commands = sim.commands().into_iter();
    commands
        .map(|(_, line)| line.replace("Function=", "").replace(KEY, "#"))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn plays_a_show_in_order_and_on_time() {
    let dir = tempfile::tempdir().unwrap();
    let sim = sim();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, Some(dir.path())).await;
    player.set_plan(Some(plan(vec![
        (
            1,
            AfterCue::Continue,
            vec![command("Cut", 2, Some(400)), command("Cut", 4, None)],
        ),
        (1, AfterCue::WaitGo, vec![command("Cut", 3, None)]),
        (30, AfterCue::Continue, vec![command("Fade", 1, None)]),
    ])));
    player.play(None).unwrap();
    let held = wait_for(&player, |v| v.state == State::Holding).await;
    assert_eq!(held.cue.as_deref(), Some("2"));
    assert_eq!(sent(&sim), ["Cut&Input=#2", "Cut&Input=#4", "Cut&Input=#3"]);
    let times: Vec<_> = sim.commands().iter().map(|(at, _)| *at).collect();
    for (from, to, expected) in [(0, 1, 400), (0, 2, 1000)] {
        let gap = (times[to] - times[from]).as_millis() as i64;
        assert!((gap - expected).abs() < 60, "{gap} ms, cần {expected}");
    }

    player.go(Some("2".into()), None).unwrap();
    player.go(Some("2".into()), None).unwrap();
    let last = wait_for(&player, |v| v.cue.as_deref() == Some("3")).await;
    assert!(last.remaining_ms.unwrap() > 29_000);
    sleep(Duration::from_millis(100)).await;
    player.stop();
    assert_eq!(player.view().state, State::Idle);
    sleep(Duration::from_millis(200)).await;
    assert_eq!(sent(&sim).last().unwrap(), "Fade&Input=#1");

    let file = std::fs::read_dir(dir.path()).unwrap().next().unwrap();
    let log = std::fs::read_to_string(file.unwrap().path()).unwrap();
    let events: Vec<_> = log
        .lines()
        .map(|l| serde_json_event(l).to_owned())
        .filter(|event| event != "air")
        .collect();
    assert_eq!(
        events,
        [
            "opened", "cue", "command", "command", "cue", "command", "go", "cue", "command",
            "stop", "end"
        ]
    );
    assert!(log.contains(r#""outcome":"done""#), "{log}");
}

fn serde_json_event(line: &str) -> &str {
    let rest = line.split_once(r#""event":""#).unwrap().1;
    rest.split_once('"').unwrap().0
}

#[tokio::test(flavor = "multi_thread")]
async fn go_before_time_is_logged_once_and_drops_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let sim = sim();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, Some(dir.path())).await;
    let items = vec![command("Cut", 2, Some(500)), command("Cut", 4, None)];
    player.set_plan(Some(plan(vec![
        (300, AfterCue::WaitGo, items),
        (300, AfterCue::Continue, vec![command("Cut", 3, None)]),
    ])));
    player.play(None).unwrap();
    sleep(Duration::from_millis(100)).await;
    player.go(Some("1".into()), None).unwrap();
    assert_eq!(player.view().cue.as_deref(), Some("2"));
    sleep(Duration::from_millis(700)).await;
    // Cue tự động tiếp tục: GO không làm gì và không ghi nhật ký.
    player.go(Some("2".into()), None).unwrap();
    assert_eq!(player.view().cue.as_deref(), Some("2"));
    assert_eq!(sent(&sim), ["Cut&Input=#2", "Cut&Input=#3"]);
    let file = std::fs::read_dir(dir.path()).unwrap().next().unwrap();
    let log = std::fs::read_to_string(file.unwrap().path()).unwrap();
    let events = log.lines().map(serde_json_event);
    assert_eq!(events.filter(|event| *event == "go").count(), 1, "{log}");
}

#[tokio::test(flavor = "multi_thread")]
async fn command_leaves_within_30_ms_of_go() {
    let sim = sim();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, None).await;
    let cues = (0..20).map(|i| (0, AfterCue::WaitGo, vec![command("Cut", i % 5 + 1, None)]));
    player.set_plan(Some(plan(cues.collect())));
    let mut took = Vec::new();
    for count in 1..=20 {
        // Ngoài cửa sổ chống bấm đúp.
        sleep(Duration::from_millis(310)).await;
        let pressed = sim.elapsed();
        player.go(None, None).unwrap();
        while sim.commands().len() < count {
            assert!(sim.elapsed() - pressed < Duration::from_secs(2));
            sleep(Duration::from_millis(1)).await;
        }
        took.push(sim.commands()[count - 1].0 - pressed);
    }
    took.sort();
    // NFR-01
    println!("GO tới lúc vMix nhận: {took:?}");
    assert!(took[18] < Duration::from_millis(30), "{took:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn never_sends_to_a_real_vmix() {
    let sim = Sim::start(SimOptions {
        pose_as_real: true,
        ..Default::default()
    })
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let Rig { player, connection } = rig(&sim, None).await;
    let web_target = web(format!("http://127.0.0.1:{}/den", sim.http_port));
    player.set_plan(Some(plan(vec![
        (
            0,
            AfterCue::Continue,
            vec![command("Cut", 2, None), web_target],
        ),
        (0, AfterCue::WaitGo, vec![command("Cut", 3, None)]),
    ])));
    assert_eq!(player.view().sending, Sending::Locked);
    player.play(None).unwrap();
    // Đồng hồ vẫn chạy để tập dượt.
    let held = wait_for(&player, |v| v.state == State::Holding).await;
    assert_eq!(held.cue.as_deref(), Some("2"));

    let snapshots = Snapshots::new(
        Gate::new(connection.view()),
        dir.path().into(),
        Duration::from_secs(1),
    );
    assert!(!snapshots.available());
    let key = format!("{KEY}1");
    assert!(snapshots.take(&key, &key).await.is_none());
    sleep(Duration::from_millis(300)).await;
    assert!(sim.commands().is_empty());
    let others: Vec<_> = sim.requests().into_keys().collect();
    assert!(!others.iter().any(|r| r.contains("/den")), "{others:?}");
    assert!(player.view().problems.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn mock_mode_rehearses_without_sending() {
    let sim = sim();
    let Rig { player, connection } = rig(&sim, None).await;
    // Kênh tally mở sau HTTP một chút. Chưa xong thì yêu cầu của nó bị đếm nhầm vào Mock Mode.
    let mut view = connection.view();
    let tally = view.wait_for(|v| v.live_tally);
    timeout(Duration::from_secs(5), tally)
        .await
        .unwrap()
        .unwrap();
    let state = connection.view().borrow().vmix.clone().unwrap();
    let info = MockInfo {
        name: "thu.rmmock".into(),
        saved_at: 0,
    };
    connection.show_mock(info, state);
    wait_phase(&connection, Phase::Mock).await;
    let before = sim.requests();
    // TC-07: HTTP Request cũng không được ra mạng.
    let device = web(format!("http://127.0.0.1:{}/thiet-bi", sim.http_port));
    player.set_plan(Some(plan(vec![(
        0,
        AfterCue::WaitGo,
        vec![device, command("Cut", 2, None)],
    )])));
    player.play(None).unwrap();
    let held = wait_for(&player, |v| v.state == State::Holding).await;
    assert_eq!((held.sending, held.done), (Sending::Mock, 2));
    sleep(Duration::from_millis(300)).await;
    assert!(player.view().problems.is_empty());
    let after = sim.requests();
    // Lần đọc trạng thái dở dang lúc vào Mock Mode có thể còn được đếm thêm.
    let extra: Vec<_> = after.keys().filter(|k| !before.contains_key(*k)).collect();
    assert!(extra.is_empty(), "{extra:?}");
    assert!(sim.commands().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_command_is_reported_and_the_show_goes_on() {
    let sim = sim();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, None).await;
    let mut unknown = command("Cut", 1, None);
    if let ItemBody::Vmix { function, .. } = &mut unknown.body {
        *function = "KhongCoHamNay".into();
    }
    let items = vec![
        unknown,
        web("http://192.0.2.1/den".into()),
        web(format!("http://127.0.0.1:{}/khong-co", sim.http_port)),
        command("Cut", 4, None),
    ];
    let ids: Vec<_> = items.iter().map(|i| i.id.clone()).collect();
    player.set_plan(Some(plan(vec![(0, AfterCue::WaitGo, items)])));
    player.play(None).unwrap();
    let view = wait_for(&player, |v| v.problems.len() == 3).await;
    let outcome = |i: usize| view.problems[&ids[i]].outcome;
    assert_eq!(outcome(0), Outcome::Rejected);
    assert!(view.problems[&ids[0]].detail.contains("KhongCoHamNay"));
    assert_eq!(outcome(1), Outcome::OtherMachine);
    assert_eq!(outcome(2), Outcome::Rejected);
    timeout(Duration::from_secs(3), async {
        while sent(&sim).last().is_none_or(|l| l != "Cut&Input=#4") {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn slow_answers_are_unknown_and_never_resent() {
    let sim = Sim::start(SimOptions {
        delay: Duration::from_millis(900),
        ..Default::default()
    })
    .unwrap();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, None).await;
    let item = command("Cut", 2, None);
    let id = item.id.clone();
    player.set_plan(Some(plan(vec![(0, AfterCue::WaitGo, vec![item])])));
    player.play(None).unwrap();
    let view = wait_for(&player, |v| !v.problems.is_empty()).await;
    assert_eq!(view.problems[&id].outcome, Outcome::Unknown);
    sleep(Duration::from_millis(1500)).await;
    let calls = sim.requests().into_iter();
    let calls: u32 = calls
        .filter(|(k, _)| k.contains("Cut"))
        .map(|(_, n)| n)
        .sum();
    assert_eq!(calls, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn losing_vmix_keeps_the_clock_and_does_not_catch_up() {
    let first = sim();
    let (http_port, push_port) = (first.http_port, first.push_port);
    let Rig { player, connection } = rig(&first, None).await;
    let mut items = Vec::new();
    for i in 0..6 {
        items.push(command("Cut", i % 3 + 1, Some(500)));
    }
    player.set_plan(Some(plan(vec![
        (3, AfterCue::Continue, items),
        (1, AfterCue::WaitGo, vec![command("Cut", 5, None)]),
    ])));
    let started = Instant::now();
    player.play(None).unwrap();
    sleep(Duration::from_millis(700)).await;
    drop(first);
    wait_phase(&connection, Phase::Retrying).await;
    let lost = wait_for(&player, |v| !v.problems.is_empty()).await;
    assert_eq!(lost.sending, Sending::Offline);
    assert!(
        lost.problems
            .values()
            .all(|p| p.outcome == Outcome::NotSent || p.outcome == Outcome::Unknown)
    );

    let second = Sim::start(SimOptions {
        http_port,
        push_port,
        ..Default::default()
    })
    .unwrap();
    wait_phase(&connection, Phase::Connected).await;
    wait_for(&player, |v| v.state == State::Holding).await;
    let took = started.elapsed().as_millis() as i64;
    assert!((took - 4000).abs() < 100, "{took} ms");
    let after = sent(&second);
    assert_eq!(after.last().unwrap(), "Cut&Input=#5");
    assert!(after.len() < 6, "có lệnh bắn bù: {after:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_to_start_without_vmix_or_cues() {
    let connection = Connection::spawn(Timing::default());
    let player = Player::spawn(&connection, Duration::from_secs(1), None);
    assert_eq!(player.play(None), Err(PlayError::NoCue));
    player.set_plan(Some(plan(vec![(1, AfterCue::Continue, vec![])])));
    assert_eq!(player.go(None, None), Err(PlayError::NotConnected));
    assert!(!player.playing());
}

#[tokio::test(flavor = "multi_thread")]
async fn takes_its_own_pictures_when_there_is_no_server() {
    let dir = tempfile::tempdir().unwrap();
    let sim = sim();
    let Rig { connection, .. } = rig(&sim, None).await;
    let store = Arc::<ThumbStore>::default();
    let snapshots = Snapshots::new(
        Gate::new(connection.view()),
        dir.path().join("Ảnh tạm"),
        Duration::from_secs(1),
    );
    // Mượn một cổng trống, để chắc chắn không có máy chủ ảnh nào.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .unwrap()
        .port();
    let timing = ThumbTiming {
        timeout: Duration::from_millis(500),
        refresh: Duration::from_secs(600),
        retry: Duration::from_secs(600),
        gap: Duration::from_millis(5),
    };
    let snapshots = Some(Arc::new(snapshots));
    let reader = ThumbReader::spawn(store.clone(), &connection, port, snapshots, timing);
    let mut changes = store.changes();
    let mut wait = async |check: &dyn Fn() -> bool| {
        timeout(Duration::from_secs(15), async {
            while !check() {
                changes.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
    };
    wait(&|| store.view().count == 19).await;
    let first = store.view();
    assert_eq!(first.source, ThumbSource::Snapshot);
    let cam_1 = format!("{KEY}1");
    assert!(store.get(&cam_1).unwrap().ends_with(&[0xff, 0xd9]));
    assert_eq!(sim.commands().len(), 19, "không chụp nguồn chỉ có tiếng");

    sim.retake();
    reader.refresh(Some(cam_1.clone()));
    wait(&|| store.view().revisions[&cam_1] != first.revisions[&cam_1]).await;
    assert_eq!(sim.commands().len(), 20);
    let left = std::fs::read_dir(dir.path().join("Ảnh tạm")).unwrap();
    assert_eq!(left.count(), 0, "ảnh tạm phải được xóa");
}

fn input(number: u32) -> InputRef {
    InputRef {
        key: format!("{KEY}{number}"),
        number,
        ..Default::default()
    }
}

/// Input 1 là logo ở kênh 1, nhường cue. Cue 1 mượn kênh 1 cho input 2.
fn plan_with_overlays(cues: Vec<(u32, AfterCue, Vec<CueItem>)>) -> Arc<Plan> {
    let mut plan = Arc::unwrap_or_clone(plan(cues));
    plan.overlays.channels = vec![ShowOverlay {
        channel: 1,
        input: input(1),
        active: true,
        mode: OverlayMode::YieldToCue,
    }];
    Arc::make_mut(&mut plan.cues[0]).overlays = vec![CueOverlay {
        channel: 1,
        input: Some(input(2)),
    }];
    Arc::new(plan)
}

async fn wait_sent(sim: &Sim, expected: &[&str]) {
    let wait = async {
        while sent(sim) != expected {
            sleep(Duration::from_millis(10)).await;
        }
    };
    let result = timeout(Duration::from_secs(5), wait).await;
    assert!(result.is_ok(), "{:?}, cần {expected:?}", sent(sim));
}

#[tokio::test(flavor = "multi_thread")]
async fn overlays_follow_the_cues() {
    let sim = sim();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, None).await;
    player.set_plan(Some(plan_with_overlays(vec![
        (30, AfterCue::Continue, vec![command("Cut", 3, None)]),
        (30, AfterCue::Continue, vec![command("Cut", 4, None)]),
        (30, AfterCue::Continue, vec![command("Cut", 5, None)]),
    ])));
    player.play(None).unwrap();
    // Nhảy liền tay: lệnh Cut đang xếp hàng có thể bị bỏ, lệnh overlay thì không.
    wait_sent(&sim, &["OverlayInput1In&Input=#2", "Cut&Input=#3"]).await;
    player.play(Some("2".into())).unwrap();
    let mut expected = vec!["OverlayInput1In&Input=#2", "Cut&Input=#3"];
    expected.extend(["OverlayInput1In&Input=#1", "Cut&Input=#4"]);
    wait_sent(&sim, &expected).await;
    player.play(Some("3".into())).unwrap();
    expected.push("Cut&Input=#5");
    wait_sent(&sim, &expected).await;
    player.stop();
    player.finish(Duration::from_secs(2)).await;
    expected.push("OverlayInput1Out");
    assert_eq!(sent(&sim), expected, "đã gửi xong trước khi thoát app");
    assert!(player.view().problems.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn overlays_and_categories_by_hand() {
    let sim = sim();
    let Rig { player, connection } = rig(&sim, None).await;
    let nothing = player.toggle_overlay(3).await.unwrap_err();
    assert_eq!(nothing.outcome, Outcome::NoInput);
    player.set_plan(Some(plan_with_overlays(vec![(
        1,
        AfterCue::WaitGo,
        vec![],
    )])));

    // Show mẫu đang bật logo ở kênh 1, nên lần đầu là tắt.
    let on_air = |on: bool| {
        let mut view = connection.view();
        async move {
            let shown = |v: &app_core::ConnectionView| {
                let vmix = v.vmix.as_ref().unwrap();
                vmix.inputs.iter().any(|i| i.overlays.contains(&1))
            };
            let wait = view.wait_for(|v| shown(v) == on);
            timeout(Duration::from_secs(5), wait)
                .await
                .unwrap()
                .unwrap();
        }
    };
    on_air(true).await;
    player.toggle_overlay(1).await.unwrap();
    on_air(false).await;
    player.toggle_overlay(1).await.unwrap();
    on_air(true).await;
    // Dòng thêm: bật đúng input đó ở kênh, thay cái đang hiện, không cần tắt trước.
    let other = InputRef {
        key: format!("{KEY}2"),
        ..Default::default()
    };
    player.show_overlay(1, Some(other)).await.unwrap();
    player.show_overlay(1, None).await.unwrap();
    on_air(false).await;
    player.select_category("Custom3").await.unwrap();
    wait_sent(
        &sim,
        &[
            "OverlayInput1Out",
            "OverlayInput1In&Input=#1",
            "OverlayInput1In&Input=#2",
            "OverlayInput1Out",
            "SelectCategory&Value=Custom3",
        ],
    )
    .await;

    // Mock Mode: báo cho người bấm biết là không có gì được gửi.
    let state = connection.view().borrow().vmix.clone().unwrap();
    let info = MockInfo {
        name: "thu.rmmock".into(),
        saved_at: 0,
    };
    connection.show_mock(info, state);
    wait_phase(&connection, Phase::Mock).await;
    let mock = player.select_category("Red").await.unwrap_err();
    assert_eq!(mock.outcome, Outcome::Mock);
    assert_eq!(sim.commands().len(), 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_overlay_command_reaches_a_real_vmix() {
    let sim = Sim::start(SimOptions {
        pose_as_real: true,
        ..Default::default()
    })
    .unwrap();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, None).await;
    player.set_plan(Some(plan_with_overlays(vec![(
        0,
        AfterCue::WaitGo,
        vec![],
    )])));
    player.play(None).unwrap();
    player.stop();
    for result in [
        player.toggle_overlay(1).await,
        player.show_overlay(1, Some(InputRef::default())).await,
        player.select_category("Red").await,
    ] {
        assert_eq!(result.unwrap_err().outcome, Outcome::Locked);
    }
    assert!(sim.commands().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn overlays_come_back_after_vmix_restarts() {
    let first = sim();
    let (http_port, push_port) = (first.http_port, first.push_port);
    let Rig { player, connection } = rig(&first, None).await;
    player.set_plan(Some(plan_with_overlays(vec![
        (1, AfterCue::Continue, vec![]),
        (0, AfterCue::WaitGo, vec![]),
        (0, AfterCue::WaitGo, vec![command("Cut", 4, None)]),
    ])));
    player.play(None).unwrap();
    wait_for(&player, |v| v.state == State::Holding).await;
    wait_sent(
        &first,
        &["OverlayInput1In&Input=#2", "OverlayInput1In&Input=#1"],
    )
    .await;
    drop(first);
    wait_phase(&connection, Phase::Retrying).await;
    // vMix mở lại từ đầu, kênh 1 đang là input khác.
    let second = Sim::start(SimOptions {
        http_port,
        push_port,
        ..Default::default()
    })
    .unwrap();
    wait_for(&player, |v| v.sending == Sending::On).await;
    sleep(Duration::from_millis(200)).await;
    assert!(sent(&second).is_empty(), "không tự gửi gì lúc vừa nối lại");
    player.go(None, None).unwrap();
    wait_sent(&second, &["OverlayInput1In&Input=#1", "Cut&Input=#4"]).await;
}

/// Kế hoạch trống có bật fade âm lượng.
fn plan_with_fade(cues: Vec<(u32, AfterCue, Vec<CueItem>)>, level: u8) -> Arc<Plan> {
    let mut plan = Arc::unwrap_or_clone(plan(cues));
    plan.info.fade = VolumeFade {
        on: true,
        ms: 400,
        level,
    };
    Arc::new(plan)
}

/// Âm lượng của từng input trong vMix giả lập.
fn volumes(sim: &Sim, numbers: &[usize]) -> Vec<u8> {
    let mut volumes = Vec::new();
    sim.change(|show| {
        volumes = numbers
            .iter()
            .map(|n| show.inputs[n - 1].volume())
            .collect()
    });
    volumes
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pressed_button_runs_at_once() {
    let sim = sim();
    let Rig { player, connection } = rig(&sim, None).await;
    let bad = web(format!("http://127.0.0.1:{}/khong-co", sim.http_port));
    let wipe = command("CubeZoom", 2, None);
    let items = vec![command("Cut", 3, None), bad.clone(), wipe.clone()];
    player.set_plan(Some(plan(vec![(30, AfterCue::Continue, items)])));

    // Không cần đang phát, và không làm đổi trạng thái phát.
    player.run_command(command("Cut", 2, None)).await.unwrap();
    assert_eq!(sent(&sim), ["Cut&Input=#2"]);
    assert_eq!(player.view().state, State::Idle);

    // Lỗi trả về cho người bấm và cũng ghi trên nút. HTTP Request cũng phải có trả lời.
    for item in [&bad, &wipe] {
        let error = player.run_command(item.clone()).await.unwrap_err();
        assert_eq!(error.outcome, Outcome::Rejected);
        assert_eq!(player.view().problems[&item.id], error);
    }
    // Bấm lại mà chạy được thì hết dấu lỗi.
    let mut fixed = wipe.clone();
    if let ItemBody::Vmix { function, .. } = &mut fixed.body {
        *function = "Wipe".into();
    }
    player.run_command(fixed).await.unwrap();
    assert!(!player.view().problems.contains_key(&wipe.id));

    let count = sim.commands().len();
    let mut gone = command("Cut", 1, None);
    if let ItemBody::Vmix { input, .. } = &mut gone.body {
        input.as_mut().unwrap().key = "không-có".into();
    }
    let error = player.run_command(gone).await.unwrap_err();
    assert_eq!(error.outcome, Outcome::MissingInput);
    let text = CueItem::new("Nhắc MC", ItemBody::Text);
    player.run_command(text).await.unwrap();
    assert_eq!(sim.commands().len(), count, "không gửi gì");

    let state = connection.view().borrow().vmix.clone().unwrap();
    let info = MockInfo {
        name: "thu.rmmock".into(),
        saved_at: 0,
    };
    connection.show_mock(info, state);
    wait_phase(&connection, Phase::Mock).await;
    let mock = player.run_command(command("Cut", 1, None)).await;
    assert_eq!(mock.unwrap_err().outcome, Outcome::Mock);
    assert_eq!(sim.commands().len(), count);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pressed_button_never_reaches_a_real_vmix() {
    let sim = Sim::start(SimOptions {
        pose_as_real: true,
        ..Default::default()
    })
    .unwrap();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, None).await;
    player.set_plan(Some(plan_with_fade(vec![], 100)));
    let device = web(format!("http://127.0.0.1:{}/den", sim.http_port));
    for item in [command("Cut", 2, None), device] {
        let error = player.run_command(item).await.unwrap_err();
        assert_eq!(error.outcome, Outcome::Locked);
    }
    assert!(sim.commands().is_empty());
    assert!(!sim.requests().keys().any(|r| r.contains("/den")));
}

#[tokio::test(flavor = "multi_thread")]
async fn volume_fades_in_with_the_picture() {
    let sim = sim();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, None).await;
    let mut plain = command("Cut", 1, None);
    if let ItemBody::Vmix { no_fade, .. } = &mut plain.body {
        *no_fade = true;
    }
    let mut item = command("SelectIndex", 8, Some(0));
    if let ItemBody::Vmix { params, .. } = &mut item.body {
        params.insert("Value".into(), "3".into());
        params.insert("Transition".into(), "Fade".into());
    }
    let items = vec![
        command("Cut", 2, None),
        // Vừa lên hình xong, tally có thể chưa về: không được đưa tiếng về 0 lần nữa.
        command("Fade", 2, None),
        plain,
        // Nguồn không có tiếng.
        command("Cut", 9, Some(0)),
        item,
        command("AudioOff", 8, None),
    ];
    player.set_plan(Some(plan_with_fade(vec![(0, AfterCue::WaitGo, items)], 80)));
    player.play(None).unwrap();
    wait_sent(
        &sim,
        &[
            "SetVolume&Input=#2&Value=0",
            "Cut&Input=#2",
            "SetVolumeFade&Input=#2&Value=80,400",
            "Fade&Input=#2",
            "SetVolumeFade&Input=#2&Value=80,400",
            "Cut&Input=#1",
            "Cut&Input=#9",
            "SelectIndex&Input=#8&Value=3",
            "SetVolume&Input=#8&Value=0",
            "Fade&Input=#8",
            "SetVolumeFade&Input=#8&Value=80,400",
            "AudioOff&Input=#8",
        ],
    )
    .await;
    assert!(player.view().problems.is_empty());
    assert_eq!(volumes(&sim, &[1, 2, 8]), [100, 80, 80]);

    // Nút bấm tay theo cùng cách. Lên hình từ lâu thì chỉ fade.
    sleep(Duration::from_millis(400)).await;
    player.run_command(command("Cut", 8, None)).await.unwrap();
    let last = sent(&sim).split_off(12);
    assert_eq!(
        last,
        ["Cut&Input=#8", "SetVolumeFade&Input=#8&Value=80,400"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn volume_comes_back_when_the_cut_fails() {
    let sim = sim();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, None).await;
    player.set_plan(Some(plan_with_fade(vec![], 100)));
    // vMix giả lập không có hàm này.
    let error = player.run_command(command("CubeZoom", 6, None)).await;
    assert_eq!(error.unwrap_err().outcome, Outcome::Rejected);
    let expected = [
        "SetVolume&Input=#6&Value=0",
        "CubeZoom&Input=#6",
        "SetVolume&Input=#6&Value=100",
    ];
    assert_eq!(sent(&sim), expected);
    assert_eq!(volumes(&sim, &[6]), [100]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_volume_command_is_sent_again() {
    let sim = sim();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, None).await;
    player.set_plan(Some(plan_with_fade(vec![], 90)));
    sim.stall(Some("SetVolumeFade"));
    let item = command("Cut", 6, None);
    let error = player.run_command(item.clone()).await.unwrap_err();
    assert_eq!(error.outcome, Outcome::Volume);
    assert_eq!(volumes(&sim, &[6]), [0], "hình đã lên mà chưa có tiếng");
    sim.stall(None);
    wait_for(&player, |v| !v.problems.contains_key(&item.id)).await;
    assert_eq!(volumes(&sim, &[6]), [90]);
    let cuts = sent(&sim);
    let cuts = cuts.iter().filter(|line| line.starts_with("Cut"));
    assert_eq!(cuts.count(), 1, "chuyển cảnh thì không bao giờ gửi lại");
}

/// Kế hoạch trống có chọn bus.
fn plan_with_buses(cues: Vec<(u32, AfterCue, Vec<CueItem>)>, buses: &[Bus]) -> Arc<Plan> {
    let mut plan = Arc::unwrap_or_clone(plan(cues));
    plan.info.buses = buses.to_vec();
    Arc::new(plan)
}

/// Các bus của một input trong vMix giả lập.
fn buses(sim: &Sim, number: usize) -> String {
    let mut buses = String::new();
    sim.change(|show| buses = show.inputs[number - 1].buses.iter().collect());
    buses
}

#[tokio::test(flavor = "multi_thread")]
async fn sound_is_routed_after_the_cut() {
    let sim = sim();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, None).await;
    let mut silent = command("Cut", 1, None);
    if let ItemBody::Vmix { no_bus, .. } = &mut silent.body {
        *no_bus = true;
    }
    let items = vec![
        command("Cut", 2, None),
        silent,
        // Nguồn không có tiếng.
        command("Cut", 9, Some(0)),
        // Không đưa gì lên hình.
        command("PreviewInput", 6, None),
        CueItem::new("", ItemBody::vmix("Cut", None)),
    ];
    let cues = vec![(0, AfterCue::WaitGo, items)];
    player.set_plan(Some(plan_with_buses(cues, &[Bus::A, Bus::C])));
    player.play(None).unwrap();
    let expected = [
        "Cut&Input=#2",
        "AudioBusOn&Input=#2&Value=A",
        "AudioBusOn&Input=#2&Value=C",
        "Cut&Input=#1",
        "Cut&Input=#9",
        "PreviewInput&Input=#6",
        "Cut",
    ];
    wait_sent(&sim, &expected).await;
    assert!(player.view().problems.is_empty());
    assert_eq!(buses(&sim, 2), "ACM", "chỉ bật thêm, không gỡ bus nào");
    assert_eq!(buses(&sim, 1), "M");

    // Cùng với fade: tiếng về đúng mức rồi mới tới bus. Lệnh tắt riêng được từng việc.
    let mut both = Arc::unwrap_or_clone(plan_with_fade(vec![], 80));
    both.info.buses = vec![Bus::B];
    player.set_plan(Some(Arc::new(both)));
    let mut only_bus = command("Cut", 7, None);
    if let ItemBody::Vmix { no_fade, .. } = &mut only_bus.body {
        *no_fade = true;
    }
    player.run_command(only_bus).await.unwrap();
    player.run_command(command("Cut", 8, None)).await.unwrap();
    let expected = [
        "Cut&Input=#7",
        "AudioBusOn&Input=#7&Value=B",
        "SetVolume&Input=#8&Value=0",
        "Cut&Input=#8",
        "SetVolumeFade&Input=#8&Value=80,400",
        "AudioBusOn&Input=#8&Value=B",
    ];
    assert_eq!(sent(&sim).split_off(7), expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_bus_never_repeats_the_cut() {
    let sim = sim();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, None).await;
    // Chuyển cảnh lỗi thì không đụng tới bus.
    player.set_plan(Some(plan_with_buses(vec![], &[Bus::A, Bus::B])));
    let error = player.run_command(command("CubeZoom", 6, None)).await;
    assert_eq!(error.unwrap_err().outcome, Outcome::Rejected);
    assert_eq!(sent(&sim), ["CubeZoom&Input=#6"]);

    // vMix nhận mà không trả lời: báo cả hai bus, không thử bus thứ hai, không gửi lại gì.
    sim.stall(Some("AudioBusOn"));
    let item = command("Cut", 6, None);
    let error = player.run_command(item.clone()).await.unwrap_err();
    assert_eq!((error.outcome, &*error.detail), (Outcome::Bus, "A, B"));
    sleep(Duration::from_millis(1300)).await;
    let expected = ["Cut&Input=#6", "AudioBusOn&Input=#6&Value=A"];
    assert_eq!(sent(&sim).split_off(1), expected);
    assert_eq!(player.view().problems[&item.id].outcome, Outcome::Bus);

    // Lỗi cả âm lượng: trả âm lượng xong vẫn còn báo bus.
    let mut both = Arc::unwrap_or_clone(plan_with_fade(vec![], 70));
    both.info.buses = vec![Bus::A];
    player.set_plan(Some(Arc::new(both)));
    let item = command("Cut", 7, None);
    sim.stall(Some("SetVolumeFade"));
    let asked = player.run_command(item.clone());
    let stall_bus = async {
        // Bus tới sau khi lệnh fade hết giờ chờ 600 ms.
        sleep(Duration::from_millis(400)).await;
        sim.stall(Some("AudioBusOn"));
    };
    let (result, ()) = tokio::join!(asked, stall_bus);
    assert_eq!(result.unwrap_err().outcome, Outcome::Volume);
    sim.stall(None);
    let id = item.id.clone();
    wait_for(&player, |v| v.problems[&id].outcome == Outcome::Bus).await;
    assert_eq!(volumes(&sim, &[7]), [70]);
}

/// Vị trí phát của từng input trong vMix giả lập.
fn positions(sim: &Sim, numbers: &[usize]) -> Vec<u64> {
    let mut positions = Vec::new();
    sim.change(|show| {
        positions = numbers
            .iter()
            .map(|n| show.inputs[n - 1].position())
            .collect()
    });
    positions
}

fn seek(sim: &Sim, numbers: &[usize]) {
    sim.change(|show| {
        for n in numbers {
            show.inputs[n - 1].seek(9000);
        }
    });
}

fn restarts(sim: &Sim) -> usize {
    let sent = sent(sim);
    sent.iter().filter(|s| s.starts_with("Restart")).count()
}

#[tokio::test(flavor = "multi_thread")]
async fn videos_go_back_to_the_start_before_the_show() {
    let sim = sim();
    let Rig { player, connection } = rig(&sim, None).await;
    // Video, Video List và video không tiếng về đầu. Nhạc nền thì không.
    let all = [6, 7, 8, 9, 20];
    seek(&sim, &all);
    let cue = |input| {
        let items = vec![command("Cut", input, None)];
        (30, AfterCue::Continue, items)
    };
    let mut show = Arc::unwrap_or_clone(plan(vec![cue(6), cue(2)]));
    player.set_plan(Some(Arc::new(show.clone())));
    player.play(None).unwrap();
    wait_sent(&sim, &["Cut&Input=#6"]).await;
    assert_eq!(positions(&sim, &all), [9000; 5], "kế hoạch chưa bật");
    player.stop();

    show.info.rewind = true;
    player.set_plan(Some(Arc::new(show)));
    player.play(Some("2".into())).unwrap();
    wait_for(&player, |v| v.item.is_some()).await;
    player.finish(Duration::from_secs(5)).await;
    assert_eq!(positions(&sim, &all), [0, 0, 0, 0, 9000]);
    assert_eq!(restarts(&sim), 4);
    let last = sent(&sim).pop().unwrap();
    assert_eq!(last, "Cut&Input=#2", "về đầu trước rồi mới chạy cue");

    // Nhảy cue giữa chừng thì không đụng tới video đang phát.
    player.play(Some("1".into())).unwrap();
    player.finish(Duration::from_secs(5)).await;
    assert_eq!(restarts(&sim), 4);

    // Bấm tay thì lúc nào cũng được.
    seek(&sim, &all);
    assert_eq!(player.rewind_videos().await, Ok(4));
    assert_eq!(positions(&sim, &all), [0, 0, 0, 0, 9000]);

    // vMix im lặng thì lệnh của cue vẫn đi, và lỗi được báo một lần cho cả loạt.
    player.stop();
    sim.stall(Some("Restart"));
    player.play(None).unwrap();
    let view = wait_for(&player, |v| v.problems.contains_key("rewind")).await;
    let problem = &view.problems["rewind"];
    assert_eq!(problem.outcome, Outcome::Unknown);
    assert!(problem.detail.contains("Quảng cáo giữa giờ"));
    player.finish(Duration::from_secs(5)).await;
    assert_eq!(sent(&sim).pop().unwrap(), "Cut&Input=#6");
    sim.stall(None);
    assert_eq!(player.rewind_videos().await, Ok(4));
    assert!(
        player.view().problems.is_empty(),
        "làm lại được thì hết báo"
    );
    drop(connection);
}

#[tokio::test(flavor = "multi_thread")]
async fn rewinding_never_reaches_a_real_vmix() {
    let sim = Sim::start(SimOptions {
        pose_as_real: true,
        ..Default::default()
    })
    .unwrap();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, None).await;
    let mut show = Arc::unwrap_or_clone(plan(vec![(30, AfterCue::Continue, vec![])]));
    show.info.rewind = true;
    show.info.buses = vec![Bus::A];
    player.set_plan(Some(Arc::new(show)));
    player.play(None).unwrap();
    let error = player.rewind_videos().await.unwrap_err();
    assert_eq!(error.outcome, Outcome::Locked);
    let error = player.run_command(command("Cut", 6, None)).await;
    assert_eq!(error.unwrap_err().outcome, Outcome::Locked);
    assert!(sim.commands().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn clip_positions_follow_the_buttons() {
    let sim = sim();
    let Rig { player, connection } = rig(&sim, None).await;
    let mut view = connection.view();
    let mut until = async |what: &str, check: &dyn Fn(&Input, u64) -> bool| {
        let wait = view.wait_for(|v| {
            let vmix = v.vmix.as_ref().unwrap();
            check(&vmix.inputs[6], vmix.read_at)
        });
        let found = timeout(Duration::from_secs(2), wait).await;
        assert!(found.is_ok(), "{what}");
    };
    let running = |i: &Input| i.state == PlayState::Running;
    player.run_command(command("Play", 7, None)).await.unwrap();
    until("đang chạy", &|i, read_at| running(i) && read_at > 0).await;
    sim.change(|show| show.inputs[6].seek(60_000));
    // Lệnh phát lại không có sự kiện nào từ vMix, app tự đọc lại.
    let restart = command("Restart", 7, None);
    sleep(Duration::from_millis(400)).await;
    player.run_command(restart).await.unwrap();
    until("về đầu", &|i, _| running(i) && i.position_ms < 1000).await;
    sleep(Duration::from_millis(500)).await;
    player.run_command(command("Pause", 7, None)).await.unwrap();
    until("dừng", &|i, read_at| {
        !running(i) && i.position_ms >= 500 && read_at == 0
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sound_is_not_cut_right_after_a_plain_cut() {
    // Không có cổng đẩy: tally tới trễ cả giây.
    let sim = Sim::start(SimOptions {
        push_port: None,
        ..Default::default()
    })
    .unwrap();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, None).await;
    player.set_plan(Some(plan_with_fade(vec![], 100)));
    // Phím C: vMix đưa input 2 từ Preview lên, app chưa kịp biết.
    let mut plain = command("Cut", 2, None);
    if let ItemBody::Vmix { input, .. } = &mut plain.body {
        *input = None;
    }
    player.run_command(plain).await.unwrap();
    player.run_command(command("Cut", 2, None)).await.unwrap();
    let expected = [
        "Cut",
        "Cut&Input=#2",
        "SetVolumeFade&Input=#2&Value=100,400",
    ];
    assert_eq!(sent(&sim), expected, "tiếng đang lên sóng bị hụt");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_real_vmix_30_is_locked_too() {
    let sim = Sim::start(SimOptions {
        pose_as_real: true,
        version: "30.0.0.12".into(),
        ..Default::default()
    })
    .unwrap();
    let Rig {
        player,
        connection: _keep,
    } = rig(&sim, None).await;
    let error = player.run_command(command("Cut", 2, None)).await;
    assert_eq!(error.unwrap_err().outcome, Outcome::Locked);
    assert!(sim.commands().is_empty());
}

fn real_vmix(version: &str) -> Sim {
    Sim::start(SimOptions {
        pose_as_real: true,
        version: version.into(),
        ..Default::default()
    })
    .unwrap()
}

fn machine(sim: &Sim, version: u32) -> RealVmix {
    RealVmix {
        host: "127.0.0.1".into(),
        port: sim.http_port,
        version,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_real_vmix_listens_only_after_permission() {
    let sim = real_vmix("30.0.0.12");
    let Rig { player, connection } = rig(&sim, None).await;
    let cut = || player.run_command(command("Cut", 2, None));

    // Chỉ đúng máy, đúng cổng, đúng phiên bản đang nối.
    let mut elsewhere = machine(&sim, 30);
    elsewhere.host = "192.168.1.100".into();
    let mut other_port = machine(&sim, 30);
    other_port.port ^= 1;
    for wrong in [elsewhere, other_port, machine(&sim, 29)] {
        assert_eq!(connection.allow(wrong), Err(AllowError::Changed));
    }
    assert_eq!(
        connection.allow(machine(&sim, 31)),
        Err(AllowError::Unsupported)
    );
    assert_eq!(cut().await.unwrap_err().outcome, Outcome::Locked);

    assert_eq!(
        connection.allow(machine(&sim, 30)),
        Ok(vec![machine(&sim, 30)])
    );
    wait_for(&player, |v| v.sending == Sending::On).await;
    sleep(Duration::from_millis(300)).await;
    assert!(
        sim.commands().is_empty(),
        "mở khóa mà tự gửi: {:?}",
        sent(&sim)
    );
    cut().await.unwrap();
    assert_eq!(sent(&sim), ["Cut&Input=#2"]);

    assert!(connection.lock().is_empty());
    assert_eq!(cut().await.unwrap_err().outcome, Outcome::Locked);
    assert_eq!(sent(&sim).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn permission_is_remembered_for_that_version_only() {
    for (remembered, sending) in [(30, Sending::On), (29, Sending::Locked)] {
        let sim = real_vmix("30.0.0.12");
        let connection = Connection::spawn(Timing::default());
        connection.restore_allowed(vec![machine(&sim, remembered)]);
        let player = Player::spawn(&connection, Duration::from_millis(600), None);
        connection.connect(endpoint(&sim));
        wait_phase(&connection, Phase::Connected).await;
        assert_eq!(player.view().sending, sending, "nhớ bản {remembered}");
    }
    // Ghi tay một bản không hỗ trợ vào file cài đặt cũng không mở được.
    let sim = real_vmix("28.0.0.42");
    let connection = Connection::spawn(Timing::default());
    connection.restore_allowed(vec![machine(&sim, 28)]);
    let player = Player::spawn(&connection, Duration::from_millis(600), None);
    connection.connect(endpoint(&sim));
    wait_phase(&connection, Phase::Connected).await;
    assert_eq!(player.view().sending, Sending::Locked);
}

#[tokio::test(flavor = "multi_thread")]
async fn locking_mid_show_stops_every_later_command() {
    let sim = real_vmix("29.0.0.48");
    let Rig { player, connection } = rig(&sim, None).await;
    connection.allow(machine(&sim, 29)).unwrap();
    wait_for(&player, |v| v.sending == Sending::On).await;
    player.set_plan(Some(plan(vec![
        (1, AfterCue::Continue, vec![command("Cut", 2, None)]),
        (1, AfterCue::Continue, vec![command("Cut", 3, None)]),
        (0, AfterCue::WaitGo, vec![command("Cut", 4, None)]),
    ])));
    player.play(None).unwrap();
    // Lệnh đầu phải tới nơi rồi mới khóa: khóa có hiệu lực ngay cả với lệnh vừa xếp hàng.
    timeout(Duration::from_secs(1), async {
        while sim.commands().is_empty() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    connection.lock();
    let held = wait_for(&player, |v| v.state == State::Holding).await;
    assert_eq!(
        (held.cue.as_deref(), held.sending),
        (Some("3"), Sending::Locked)
    );
    sleep(Duration::from_millis(200)).await;
    assert_eq!(sent(&sim), ["Cut&Input=#2"]);
}
