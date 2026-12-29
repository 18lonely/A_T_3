//! Chạy lõi kết nối thật với vMix giả lập qua mạng loopback.

use std::{sync::Arc, time::Duration};

use app_core::{Connection, ConnectionView, Endpoint, Phase, Timing, VmixErrorCode};
use tokio::time::timeout;
use vmix_sim::{Sim, SimOptions};

fn timing() -> Timing {
    Timing {
        timeout: Duration::from_millis(400),
        retry: Duration::from_millis(100),
        first_retry: Duration::from_millis(50),
        // Dài hơn thời gian chờ của kiểm thử: thay đổi chỉ có thể tới qua TCP.
        refresh: Duration::from_secs(60),
        refresh_without_push: Duration::from_millis(100),
    }
}

fn endpoint(sim: &Sim) -> Endpoint {
    Endpoint {
        host: "127.0.0.1".into(),
        http_port: sim.http_port,
        push_port: sim.push_port.unwrap_or(1),
    }
}

async fn wait_for(
    connection: &Connection,
    what: &str,
    check: impl Fn(&ConnectionView) -> bool,
) -> Arc<ConnectionView> {
    let mut view = connection.view();
    let result = timeout(Duration::from_secs(5), view.wait_for(|v| check(v))).await;
    match result {
        Ok(found) => found.unwrap().clone(),
        Err(_) => panic!(
            "không thấy: {what}; hiện tại {:?}",
            connection.view().borrow()
        ),
    }
}

fn tally(view: &ConnectionView) -> String {
    let inputs = &view.vmix.as_ref().unwrap().inputs;
    inputs
        .iter()
        .map(|i| format!("{:?}", i.tally).remove(0))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_inputs_and_follows_pushed_tally() {
    let sim = Sim::start(SimOptions::default()).unwrap();
    let connection = Connection::spawn(timing());
    connection.connect(endpoint(&sim));
    let view = wait_for(&connection, "nối được", |v| v.live_tally).await;
    let vmix = view.vmix.as_ref().unwrap();
    assert_eq!(vmix.inputs.len(), 22);
    assert_eq!(vmix.inputs[1].title, "Cam 2 · Dẫn chương trình");
    assert_eq!(&tally(&view)[..3], "PPO");
    assert_eq!(vmix.inputs[10].overlays, [1]);

    sim.call("Cut", Some("3")).unwrap();
    wait_for(&connection, "Cam 3 lên sóng", |v| {
        v.vmix
            .as_ref()
            .is_some_and(|s| s.program == Some(3) && s.preview == Some(1))
    })
    .await;

    // Thêm input: chuỗi tally dài ra, lõi phải tự đọc lại danh sách.
    sim.change(|show| show.add("Video", "Tin nóng.mp4".into(), 5000, Some(false)));
    wait_for(&connection, "input mới", |v| {
        v.vmix.as_ref().is_some_and(|s| s.inputs.len() == 23)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn works_without_the_push_port() {
    let sim = Sim::start(SimOptions {
        push_port: None,
        ..Default::default()
    })
    .unwrap();
    let connection = Connection::spawn(timing());
    connection.connect(endpoint(&sim));
    wait_for(&connection, "nối được", |v| {
        v.phase == Phase::Connected
    })
    .await;
    sim.call("CutDirect", Some("6")).unwrap();
    let view = wait_for(&connection, "đọc định kỳ", |v| {
        v.vmix.as_ref().is_some_and(|s| s.program == Some(6))
    })
    .await;
    assert!(!view.live_tally);
}

#[tokio::test(flavor = "multi_thread")]
async fn keeps_last_state_and_reconnects() {
    let sim = Sim::start(SimOptions::default()).unwrap();
    let (http, push) = (sim.http_port, sim.push_port);
    let connection = Connection::spawn(timing());
    connection.connect(endpoint(&sim));
    wait_for(&connection, "nối được", |v| v.live_tally).await;

    drop(sim);
    let lost = wait_for(&connection, "mất kết nối", |v| {
        v.phase == Phase::Retrying
    })
    .await;
    assert!(lost.error.is_some() && lost.lost_at.is_some() && !lost.live_tally);
    assert_eq!(lost.vmix.as_ref().unwrap().inputs.len(), 22);

    let _sim = Sim::start(SimOptions {
        http_port: http,
        push_port: push,
        ..Default::default()
    })
    .unwrap();
    let back = wait_for(&connection, "nối lại", |v| v.live_tally).await;
    assert!(back.error.is_none() && back.lost_at.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn reports_why_it_cannot_connect() {
    let slow = Sim::start(SimOptions {
        delay: Duration::from_secs(5),
        ..Default::default()
    })
    .unwrap();
    let connection = Connection::spawn(timing());
    connection.connect(endpoint(&slow));
    let failed = |v: &ConnectionView| v.phase == Phase::Retrying;
    let view = wait_for(&connection, "hết thời gian", failed).await;
    assert_eq!(view.error.as_ref().unwrap().code, VmixErrorCode::Timeout);
    assert!(view.lost_at.is_none() && view.vmix.is_none());

    // Nối sang cổng 8099: có máy trả lời nhưng không phải HTTP.
    let mut wrong = endpoint(&slow);
    wrong.http_port = slow.push_port.unwrap();
    connection.connect(wrong);
    let port = slow.push_port.unwrap();
    let view = wait_for(&connection, "sai cổng", |v| failed(v) && v.port == port).await;
    assert_ne!(view.error.as_ref().unwrap().code, VmixErrorCode::Timeout);

    connection.disconnect();
    let idle = wait_for(&connection, "đã ngắt", |v| v.phase == Phase::Idle).await;
    assert_eq!(*idle, ConnectionView::default());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_push_port_does_not_freeze_the_tally() {
    let sim = Sim::start(SimOptions {
        push_port: None,
        ..Default::default()
    })
    .unwrap();
    // Cổng mở mà không bao giờ trả lời, giống lúc tường lửa nuốt gói tin.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let connection = Connection::spawn(Timing {
        timeout: Duration::from_secs(2),
        ..timing()
    });
    connection.connect(Endpoint {
        push_port: silent.local_addr().unwrap().port(),
        ..endpoint(&sim)
    });
    wait_for(&connection, "nối được", |v| {
        v.phase == Phase::Connected
    })
    .await;
    for camera in [3, 2, 1, 3, 2, 1] {
        sim.call("CutDirect", Some(&camera.to_string())).unwrap();
        let mut view = connection.view();
        let shown = view.wait_for(|v| v.vmix.as_ref().unwrap().program == Some(camera));
        let shown = timeout(Duration::from_secs(1), shown).await;
        assert!(shown.is_ok(), "tally đứng hình khi đang thử lại cổng đẩy");
        drop(shown);
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}
