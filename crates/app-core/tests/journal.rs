//! Nhật ký lệnh và nhật ký phát của một lượt phát với vMix giả lập (FR-80, FR-81).

use std::{sync::Arc, time::Duration};

use app_core::{
    AirEnd, Connection, Endpoint, Entry, Logs, Outcome, Phase, Player, Source, State, Timing,
};
use domain::{AfterCue, Cue, CueItem, InputRef, ItemBody, Plan};
use tokio::time::{sleep, timeout};
use vmix_sim::{Sim, SimOptions};

const KEY: &str = "5e1f0000-0000-4000-8000-00000000000";

fn command(function: &str, number: u32, title: &str, value: &str) -> CueItem {
    let input = InputRef {
        key: format!("{KEY}{number}"),
        number,
        title: title.into(),
        ..Default::default()
    };
    let mut body = ItemBody::vmix(function, Some(input));
    if let ItemBody::Vmix { params, .. } = &mut body
        && !value.is_empty()
    {
        params.insert("Value".into(), value.into());
        params.insert("Transition".into(), "Cut".into());
    }
    CueItem::new("", body)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_show_leaves_a_readable_record() {
    let dir = tempfile::tempdir().unwrap();
    let sim = Sim::start(SimOptions::default()).unwrap();
    let connection = Connection::spawn(Timing::default());
    let folder = dir.path().join("logs");
    let logs = Logs::new(folder.clone());
    let player = Player::spawn(
        &connection,
        Duration::from_millis(600),
        Some(folder.clone()),
    );
    let mut view = connection.view();
    connection.connect(Endpoint {
        host: "127.0.0.1".into(),
        http_port: sim.http_port,
        push_port: sim.push_port.unwrap(),
    });
    let connected = view.wait_for(|v| v.phase == Phase::Connected && v.live_tally);
    timeout(Duration::from_secs(8), connected)
        .await
        .unwrap()
        .unwrap();

    let mut plan = Plan::new("Thử");
    let items = vec![
        command("Cut", 2, "Cam 2", ""),
        command("KhongCo", 3, "=Cam 3", ""),
    ];
    plan.cues.push(Arc::new(Cue {
        id: "1".into(),
        name: "Mở màn".into(),
        length: 1,
        after: AfterCue::WaitGo,
        items,
        ..Default::default()
    }));
    player.set_plan(Some(Arc::new(plan)));
    player.play(None).unwrap();
    while player.view().state != State::Holding {
        sleep(Duration::from_millis(20)).await;
    }
    // Quảng cáo: hai mục của cùng một Video List là hai lần lên sóng.
    for item in ["2", "3"] {
        let list = command("SelectIndex", 8, "Quảng cáo giữa giờ", item);
        player.run_command(list).await.unwrap();
        sleep(Duration::from_millis(800)).await;
    }
    sim.call("OverlayInput1Out", None).unwrap();
    sleep(Duration::from_millis(200)).await;

    let [day] = &logs.days()[..] else {
        panic!("{:?}", logs.days());
    };
    let still = logs.air(day).unwrap();
    assert_eq!(still.last().unwrap().end, AirEnd::OnAir);
    player.stop();
    player.finish(Duration::from_secs(1)).await;
    player.close();

    let page = logs.commands(day, 0).unwrap();
    let commands: Vec<_> = page
        .rows
        .iter()
        .filter_map(|row| match &row.entry {
            Entry::Command {
                source,
                function,
                item,
                outcome,
                ..
            } => Some((source.unwrap(), function.as_str(), item.as_str(), *outcome)),
            _ => None,
        })
        .collect();
    assert_eq!(
        commands,
        [
            (Source::Show, "Cut", "Cam 2", Outcome::Done),
            (Source::Show, "KhongCo", "=Cam 3", Outcome::Rejected),
            (
                Source::App,
                "SelectIndex",
                "Quảng cáo giữa giờ",
                Outcome::Done
            ),
            (
                Source::App,
                "SelectIndex",
                "Quảng cáo giữa giờ",
                Outcome::Done
            ),
        ]
    );

    let air = logs.air(day).unwrap();
    let rows: Vec<_> = air
        .iter()
        .map(|row| (row.slot, row.title.as_str(), row.item.as_str(), row.end))
        .collect();
    let list = "Quảng cáo giữa giờ";
    let mut expected = vec![
        (0, "Cam 1 · Toàn cảnh", "", AirEnd::Ended),
        (1, "Logo chương trình.png", "", AirEnd::Ended),
        (0, "Cam 2 · Dẫn chương trình", "", AirEnd::Ended),
        (0, list, "TVC Xe điện.mp4", AirEnd::Ended),
        (0, list, "TVC Nước giải khát.mp4", AirEnd::Lost),
    ];
    let mut rows = rows;
    expected.sort_by_key(|r| (r.0, r.1, r.2));
    rows.sort_by_key(|r| (r.0, r.1, r.2));
    assert_eq!(rows, expected);
    for pair in air
        .iter()
        .filter(|r| r.slot == 0)
        .collect::<Vec<_>>()
        .windows(2)
    {
        assert_eq!(
            pair[0].to.as_ref(),
            Some(&pair[1].from),
            "không hở, không chồng"
        );
    }
    assert!(air.iter().all(|row| row.ms.is_some()));

    let csv = String::from_utf8(logs.commands_csv(day).unwrap()).unwrap();
    let lines: Vec<_> = csv.trim_start_matches('\u{feff}').lines().collect();
    assert_eq!(
        lines[0],
        "Ngày;Giờ;Nguồn;Nội dung;Kết quả;Chi tiết;Đã gửi;Mất (ms)"
    );
    assert!(lines[1].ends_with(";;Mở app;;;;"), "{}", lines[1]);
    let cut = lines.iter().find(|l| l.contains("Cut: Cam 2")).unwrap();
    let sent = format!(";Tự chạy;Cut: Cam 2;Xong;;Function=Cut&Input={KEY}2;");
    assert!(cut.contains(&sent), "{cut}");
    assert!(csv.contains("vMix báo lỗi"));
    assert!(csv.contains("Vào cue 1: Mở màn"));

    let csv = String::from_utf8(logs.air_csv(day).unwrap()).unwrap();
    assert!(csv.contains("Ngày;Lên sóng;Kết thúc;Thời lượng;Vị trí;Số;Input;Mục;Ghi chú"));
    assert!(
        csv.contains(";Overlay 1;11;Logo chương trình.png;;"),
        "{csv}"
    );
    assert!(csv.contains(";Program;8;Quảng cáo giữa giờ;TVC Xe điện.mp4;"));
}
