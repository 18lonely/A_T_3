//! Đọc ảnh thu nhỏ và Mock Mode, chạy với vMix giả lập qua mạng loopback.

use std::{sync::Arc, time::Duration};

use app_core::{
    Connection, Endpoint, MockInfo, Phase, ThumbReader, ThumbSource, ThumbStore, ThumbTiming,
    ThumbsView, Timing,
};
use tokio::time::{sleep, timeout};
use vmix_sim::{Sim, SimOptions};

const CAM_1: &str = "5e1f0000-0000-4000-8000-000000000001";
const MICRO: &str = "5e1f0000-0000-4000-8000-000000000012";

struct Rig {
    connection: Connection,
    store: Arc<ThumbStore>,
    reader: ThumbReader,
}

/// Mọi chu kỳ dài hơn thời gian kiểm thử, trừ khi nêu `every`.
fn rig(sim: &Sim, thumb_port: u16, every: Duration) -> Rig {
    let connection = Connection::spawn(Timing::default());
    let store = Arc::<ThumbStore>::default();
    let timing = ThumbTiming {
        timeout: Duration::from_secs(2),
        refresh: every,
        retry: every,
        gap: Duration::from_millis(5),
    };
    let reader = ThumbReader::spawn(store.clone(), &connection, thumb_port, None, timing);
    connection.connect(endpoint(sim));
    Rig {
        connection,
        store,
        reader,
    }
}

fn endpoint(sim: &Sim) -> Endpoint {
    Endpoint {
        host: "127.0.0.1".into(),
        http_port: sim.http_port,
        push_port: sim.push_port.unwrap_or(1),
    }
}

async fn wait_for(store: &ThumbStore, check: impl Fn(&ThumbsView) -> bool) -> ThumbsView {
    let mut changes = store.changes();
    let result = timeout(Duration::from_secs(8), async {
        loop {
            let view = store.view();
            if check(&view) {
                return view;
            }
            changes.changed().await.unwrap();
        }
    })
    .await;
    result.unwrap_or_else(|_| panic!("hiện tại {:?}", store.view()))
}

fn sim(thumb_port: Option<u16>) -> Sim {
    Sim::start(SimOptions {
        thumb_port,
        ..Default::default()
    })
    .unwrap()
}

/// App chỉ được đọc: không gọi hàm vMix, không bắt máy chủ ảnh chụp lại.
fn assert_read_only(sim: &Sim) {
    for request in sim.requests().keys() {
        let sends = ["Function", "FUNCTION", "regen"];
        assert!(!sends.iter().any(|s| request.contains(s)), "{request}");
    }
}

const NEVER: Duration = Duration::from_secs(600);

#[tokio::test(flavor = "multi_thread")]
async fn reads_pictures_and_refreshes_only_what_is_asked() {
    let sim = sim(Some(0));
    let rig = rig(&sim, sim.thumb_port.unwrap(), NEVER);
    let first = wait_for(&rig.store, |v| v.source == ThumbSource::Ready).await;
    // 22 input trừ ba nguồn chỉ có tiếng, cộng 5 mục của Video List.
    assert_eq!(first.count, 24);
    assert!(rig.store.get(CAM_1).unwrap().starts_with(&[0xff, 0xd8]));
    assert!(rig.store.get(MICRO).is_none());

    let asked = |key: &str| sim.requests()[&format!("GET /key/{key}.jpg")];
    sim.retake();
    rig.reader.refresh(Some(CAM_1.into()));
    let second = wait_for(&rig.store, |v| v.revisions[CAM_1] != first.revisions[CAM_1]).await;
    let changed = first
        .revisions
        .iter()
        .filter(|(k, r)| second.revisions[*k] != **r);
    assert_eq!(changed.count(), 1);
    assert_eq!((asked(CAM_1), asked(MICRO)), (2, 1));

    rig.reader.refresh(None);
    wait_for(&rig.store, |v| {
        let differs = |key: &String| v.revisions[key] != second.revisions[key];
        second.revisions.keys().filter(|k| *k != CAM_1).all(differs)
    })
    .await;
    // Ảnh Cam 1 không đổi so với lần trước nên số bản giữ nguyên.
    assert_eq!(rig.store.view().revisions[CAM_1], second.revisions[CAM_1]);

    sim.change(|show| show.add("Video", "Tin nóng.mp4".into(), 5000, Some(false)));
    wait_for(&rig.store, |v| v.count == 25).await;
    assert_read_only(&sim);
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_every_list_item_from_the_picture_server() {
    let sim = sim(Some(0));
    let rig = rig(&sim, sim.thumb_port.unwrap(), NEVER);
    let mut view = rig.connection.view();
    let scanned = view.wait_for(|v| {
        let lists = v.vmix.iter().flat_map(|v| &v.inputs);
        let mut lists = lists.filter(|i| !i.items.is_empty());
        lists.any(|i| i.items.iter().all(|item| item.duration_ms.is_some()))
    });
    let scanned = timeout(Duration::from_secs(8), scanned).await.unwrap();
    let list = scanned.unwrap().vmix.as_ref().unwrap().inputs[7].clone();
    let items: Vec<_> = list
        .items
        .iter()
        .map(|i| (i.name.as_str(), i.duration_ms.unwrap()))
        .collect();
    assert_eq!(
        items[1..4],
        [
            ("TVC Xe điện.mp4", 30_000),
            ("TVC Nước giải khát.mp4", 15_000),
            ("Trailer phim cuối tuần.mp4", 45_480),
        ]
    );
    // Mỗi mục một ảnh khác nhau, và ảnh của danh sách là ảnh của mục đang chọn.
    wait_for(&rig.store, |v| v.count == 24).await;
    let picture = |key: &str| rig.store.get(key).unwrap();
    assert_eq!(picture(&list.key), picture(&list.items[0].key));
    assert_ne!(picture(&list.items[0].key), picture(&list.items[1].key));

    // Đổi thứ tự trong vMix: ảnh và thời lượng đi theo file.
    let before = picture(&list.items[4].key);
    sim.change(|show| show.inputs[7].items.reverse());
    rig.connection.retry_now();
    let mut view = rig.connection.view();
    let moved = view.wait_for(|v| {
        let list = v.vmix.as_ref().map(|v| &v.inputs[7]);
        list.is_some_and(|l| l.items[0].name.starts_with("Thông báo"))
    });
    let moved = timeout(Duration::from_secs(8), moved).await.unwrap();
    let first = moved.unwrap().vmix.as_ref().unwrap().inputs[7].items[0].clone();
    assert_eq!(first.key, list.items[4].key);
    assert_eq!(picture(&first.key), before);
    assert_read_only(&sim);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_port_takes_effect_at_once() {
    let sim = sim(Some(0));
    let rig = rig(&sim, 1, NEVER);
    wait_for(&rig.store, |v| v.source == ThumbSource::Missing).await;
    rig.reader.configure(sim.thumb_port.unwrap(), NEVER);
    wait_for(&rig.store, |v| {
        v.source == ThumbSource::Ready && v.count == 24
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn finds_a_server_that_starts_later() {
    let sim = sim(None);
    // Mượn một cổng trống rồi trả lại, để lúc đầu không có ai nghe.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .unwrap()
        .port();
    let rig = rig(&sim, port, Duration::from_millis(200));
    let view = wait_for(&rig.store, |v| v.source == ThumbSource::Missing).await;
    assert_eq!(view.count, 0);
    let _later = Sim::start(SimOptions {
        thumb_port: Some(port),
        ..Default::default()
    })
    .unwrap();
    wait_for(&rig.store, |v| v.count == 24).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mock_mode_sends_nothing() {
    let sim = sim(Some(0));
    let rig = rig(&sim, sim.thumb_port.unwrap(), Duration::from_millis(100));
    wait_for(&rig.store, |v| v.count == 24).await;
    let mut view = rig.connection.view();
    let known = view.wait_for(|v| {
        let list = v.vmix.as_ref().map(|v| &v.inputs[7]);
        list.is_some_and(|l| l.items.iter().all(|i| i.duration_ms.is_some()))
    });
    timeout(Duration::from_secs(8), known)
        .await
        .unwrap()
        .unwrap();
    let live = view.borrow_and_update().vmix.clone().unwrap();
    let pictures = rig.store.active();

    let info = MockInfo {
        name: "a.rmmock".into(),
        saved_at: 1,
    };
    rig.connection.show_mock(info, live.clone());
    rig.store.set_mock(Some(pictures));
    let mock = view.wait_for(|v| v.phase == Phase::Mock).await.unwrap();
    let state = mock.vmix.clone().unwrap();
    drop(mock);
    assert_eq!(state.inputs[0].key, live.inputs[0].key);
    assert_eq!((state.program, state.preview), (None, None));
    assert_eq!(state.inputs[7].items, live.inputs[7].items);
    assert_eq!(rig.store.view().source, ThumbSource::Mock);

    // Chờ các yêu cầu đang dở kết thúc rồi mới đếm.
    sleep(Duration::from_millis(300)).await;
    let before = sim.requests();
    rig.connection.retry_now();
    rig.reader.refresh(None);
    rig.reader.refresh(Some(CAM_1.into()));
    sleep(Duration::from_millis(500)).await;
    assert_eq!(sim.requests(), before, "không có yêu cầu mới nào");
    assert!(rig.store.get(CAM_1).is_some());

    rig.store.set_mock(None);
    assert_eq!(rig.store.view().count, 0);
    rig.connection.connect(endpoint(&sim));
    wait_for(&rig.store, |v| {
        v.source == ThumbSource::Ready && v.count == 24
    })
    .await;
    assert_read_only(&sim);
}
