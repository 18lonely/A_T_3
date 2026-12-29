//! Quét thời lượng Video List qua vMix giả lập (FR-13, BR-32).

use std::{sync::Arc, time::Duration};

use app_core::{
    Connection, Endpoint, Gate, MockInfo, Phase, Player, ScanError, Snapshots, ThumbReader,
    ThumbSource, ThumbStore, ThumbTiming, Timing,
};
use domain::{AfterCue, Cue, CueItem, InputRef, ItemBody, Plan};
use tokio::time::{sleep, timeout};
use vmix::Input;
use vmix_sim::{Sim, SimOptions};

const LIST: &str = "5e1f0000-0000-4000-8000-000000000008";
const CAM_2: &str = "5e1f0000-0000-4000-8000-000000000002";

struct Rig {
    sim: Sim,
    connection: Connection,
    player: Arc<Player>,
}

async fn rig(options: SimOptions) -> Rig {
    let sim = Sim::start(options).unwrap();
    let connection = Connection::spawn(Timing::default());
    let player = Arc::new(Player::spawn(&connection, Duration::from_millis(600), None));
    connection.connect(Endpoint {
        host: "127.0.0.1".into(),
        http_port: sim.http_port,
        push_port: sim.push_port.unwrap(),
    });
    let rig = Rig {
        sim,
        connection,
        player,
    };
    rig.wait(Phase::Connected).await;
    rig
}

impl Rig {
    async fn wait(&self, phase: Phase) {
        let mut view = self.connection.view();
        let wait = view.wait_for(|v| v.phase == phase && v.vmix.is_some());
        timeout(Duration::from_secs(8), wait)
            .await
            .unwrap()
            .unwrap();
    }

    fn list(&self) -> Input {
        let view = self.connection.view().borrow().clone();
        view.vmix.as_ref().unwrap().inputs[7].clone()
    }

    /// Các lệnh đã gửi, bỏ khóa và lệnh chụp ảnh.
    fn sent(&self) -> Vec<String> {
        let commands = self.sim.commands().into_iter();
        commands
            .map(|(_, line)| line.replace("Function=", "").replace(LIST, "#8"))
            .filter(|line| !line.starts_with("Snapshot"))
            .collect()
    }

    async fn sent_is(&self, expected: &[&str]) {
        let wait = async {
            while self.sent() != expected {
                sleep(Duration::from_millis(10)).await;
            }
        };
        if timeout(Duration::from_secs(5), wait).await.is_err() {
            assert_eq!(self.sent(), expected);
        }
    }

    /// Bắt đầu quét cả danh sách, trả về khi vMix đã nhận lệnh đầu tiên.
    async fn scan_in_background(
        &self,
    ) -> tokio::task::JoinHandle<Result<app_core::ScanResult, ScanError>> {
        let player = self.player.clone();
        let task = tokio::spawn(async move { player.scan_list(LIST, 1..=5, None).await });
        while self.sent().is_empty() {
            sleep(Duration::from_millis(5)).await;
        }
        task
    }
}

fn cut(key: &str) -> CueItem {
    let input = InputRef {
        key: key.into(),
        ..Default::default()
    };
    CueItem::new("", ItemBody::vmix("Cut", Some(input)))
}

fn plan(items: Vec<CueItem>) -> Option<Arc<Plan>> {
    let mut plan = Plan::new("Thử");
    plan.cues.push(Arc::new(Cue {
        id: "1".into(),
        length: 30,
        after: AfterCue::WaitGo,
        items,
        ..Default::default()
    }));
    Some(Arc::new(plan))
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_each_item_then_returns_to_the_old_one() {
    let rig = rig(SimOptions::default()).await;
    rig.sim.change(|show| {
        show.call("SelectIndex", Some(LIST), Some("2"), Default::default())
            .unwrap()
    });
    rig.connection.retry_now();
    let mut view = rig.connection.view();
    let selected = view.wait_for(|v| {
        let list = v.vmix.as_ref().map(|v| &v.inputs[7]);
        list.is_some_and(|l| l.selected == Some(2) && l.items[1].duration_ms.is_some())
    });
    timeout(Duration::from_secs(8), selected)
        .await
        .unwrap()
        .unwrap();

    let result = rig.player.scan_list(LIST, 3..=5, None).await.unwrap();
    assert_eq!((result.read, result.missing), (3, vec![]));
    rig.sent_is(&[
        "SelectIndex&Input=#8&Value=3",
        "SelectIndex&Input=#8&Value=4",
        "SelectIndex&Input=#8&Value=5",
        "SelectIndex&Input=#8&Value=2",
    ])
    .await;
    let known = view.wait_for(|v| {
        let items = &v.vmix.as_ref().unwrap().inputs[7].items;
        items[4].duration_ms.is_some()
    });
    timeout(Duration::from_secs(8), known)
        .await
        .unwrap()
        .unwrap();
    let durations = rig.list().items.into_iter().map(|i| i.duration_ms);
    // Mục 1 và 2 không cần quét: app biết sẵn vì vMix từng chọn chúng.
    let expected = [90_000, 30_000, 15_000, 45_480, 20_000].map(Some);
    assert!(durations.eq(expected));
    assert_eq!(rig.player.view().scan, None);
    assert!(rig.player.view().problems.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_with_a_reason_and_sends_nothing() {
    let rig = rig(SimOptions::default()).await;
    let scan = |key: &'static str, to| rig.player.scan_list(key, 1..=to, None);
    assert_eq!(scan(CAM_2, 1).await, Err(ScanError::NotFound));
    assert_eq!(scan("không-có", 1).await, Err(ScanError::NotFound));
    assert_eq!(scan(LIST, 6).await, Err(ScanError::NotFound));

    rig.player.set_plan(plan(vec![]));
    rig.player.play(None).unwrap();
    assert_eq!(scan(LIST, 5).await, Err(ScanError::Playing));
    rig.player.stop();

    rig.sim.call("OverlayInput2In", Some(LIST)).unwrap();
    let mut view = rig.connection.view();
    let on = view.wait_for(|v| v.vmix.as_ref().unwrap().inputs[7].on_air());
    timeout(Duration::from_secs(5), on).await.unwrap().unwrap();
    assert_eq!(scan(LIST, 5).await, Err(ScanError::OnAir));

    let state = rig.connection.view().borrow().vmix.clone().unwrap();
    let info = MockInfo {
        name: "a.rmmock".into(),
        saved_at: 0,
    };
    rig.connection.show_mock(info, state);
    rig.wait(Phase::Mock).await;
    assert_eq!(scan(LIST, 5).await, Err(ScanError::Mock));
    assert!(rig.sent().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn never_scans_a_real_vmix() {
    let rig = rig(SimOptions {
        pose_as_real: true,
        ..Default::default()
    })
    .await;
    let result = rig.player.scan_list(LIST, 1..=5, None).await;
    assert_eq!(result, Err(ScanError::Locked));
    assert!(rig.sim.commands().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn starting_the_show_puts_the_list_back_first() {
    let rig = rig(SimOptions::default()).await;
    rig.player.set_plan(plan(vec![cut(LIST)]));
    let scan = rig.scan_in_background().await;
    assert_eq!(rig.player.view().scan.unwrap().total, 5);
    let busy = rig.player.scan_list(LIST, 1..=1, None).await;
    assert_eq!(busy, Err(ScanError::Busy));
    let before = rig.sent().len();
    rig.player.go(None, None).unwrap();
    assert_eq!(scan.await.unwrap(), Err(ScanError::Playing));
    sleep(Duration::from_millis(400)).await;
    let sent = rig.sent();
    assert_eq!(
        sent[sent.len() - 2..],
        ["SelectIndex&Input=#8&Value=1", "Cut&Input=#8"],
        "{sent:?}"
    );
    assert!(sent.len() <= before + 3, "không quét tiếp khi đang phát");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_for_the_list_stops_the_scan() {
    let rig = rig(SimOptions::default()).await;
    let scan = rig.scan_in_background().await;
    // Lệnh cho nguồn khác thì không ảnh hưởng.
    rig.player.run_command(cut(CAM_2)).await.unwrap();
    assert!(rig.player.view().scan.is_some());
    rig.player.run_command(cut(LIST)).await.unwrap();
    assert_eq!(scan.await.unwrap(), Err(ScanError::Stopped));
    let sent = rig.sent();
    assert_eq!(
        sent[sent.len() - 2..],
        ["SelectIndex&Input=#8&Value=1", "Cut&Input=#8"]
    );

    // Người khác cắt thẳng trong vMix: để yên, không đổi mục đang lên hình.
    rig.sim.call("CutDirect", Some(CAM_2)).unwrap();
    let mut view = rig.connection.view();
    let off = view.wait_for(|v| !v.vmix.as_ref().unwrap().inputs[7].on_air());
    timeout(Duration::from_secs(5), off).await.unwrap().unwrap();
    let count = rig.sent().len();
    let player = rig.player.clone();
    let scan = tokio::spawn(async move { player.scan_list(LIST, 2..=5, None).await });
    while rig.sent().len() == count {
        sleep(Duration::from_millis(5)).await;
    }
    rig.sim.call("CutDirect", Some(LIST)).unwrap();
    assert_eq!(scan.await.unwrap(), Err(ScanError::OnAir));
    sleep(Duration::from_millis(200)).await;
    let last = rig.sent().pop().unwrap();
    assert_ne!(last, "SelectIndex&Input=#8&Value=1");
}

#[tokio::test(flavor = "multi_thread")]
async fn takes_a_picture_of_each_item_without_a_picture_server() {
    let dir = tempfile::tempdir().unwrap();
    let rig = rig(SimOptions::default()).await;
    let gate = Gate::new(rig.connection.view());
    let snapshots = Snapshots::new(gate, dir.path().into(), Duration::from_secs(1));
    let snapshots = Arc::new(snapshots);
    let store = Arc::<ThumbStore>::default();
    let timing = ThumbTiming {
        timeout: Duration::from_millis(300),
        refresh: Duration::from_secs(600),
        retry: Duration::from_secs(600),
        gap: Duration::from_millis(1),
    };
    let _reader = ThumbReader::spawn(
        store.clone(),
        &rig.connection,
        1,
        Some(snapshots.clone()),
        timing,
    );
    let mut changes = store.changes();
    while store.view().source != ThumbSource::Snapshot {
        changes.changed().await.unwrap();
    }
    let pictures = Some((&*snapshots, &*store));
    let result = rig.player.scan_list(LIST, 1..=2, pictures).await.unwrap();
    assert_eq!(result.read, 2);
    let list = rig.list();
    let [one, two] = [0, 1].map(|i| store.get(&list.items[i].key).unwrap());
    assert_ne!(one, two);
    assert_eq!(store.get(&list.items[2].key), None);
}
