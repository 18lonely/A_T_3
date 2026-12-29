//! Mixer (F-19): kéo fader, tắt bật, nhóm âm lượng và fade của cue cùng lúc.

mod common;

use std::{sync::Arc, time::Duration};

use app_core::{LevelReader, Outcome, Strip};
use common::{Rig, input, key, rig};
use domain::{AfterCue, Cue, CueItem, ItemBody, VolumeFade, VolumeGroup};
use tokio::time::{Instant, sleep, timeout};
use vmix_sim::SimOptions;

fn strip(number: u32) -> Strip {
    Strip::Input { key: key(number) }
}

fn cut(number: u32) -> CueItem {
    CueItem::new("", ItemBody::vmix("Cut", Some(input(number))))
}

/// Mở kế hoạch có fade khi lên hình và một cue giữ nguyên.
fn open_with_fade(rig: &Rig, items: Vec<CueItem>, ms: u32) {
    rig.open(|plan| {
        plan.info.fade = VolumeFade {
            on: true,
            ms,
            level: 90,
        };
        plan.cues.push(Arc::new(Cue {
            id: "1".into(),
            name: "Cue".into(),
            length: 60,
            after: AfterCue::WaitGo,
            items,
            ..Default::default()
        }));
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn dragging_sends_at_most_one_command_each_80_ms_and_always_the_last() {
    let dir = tempfile::tempdir().unwrap();
    let rig = rig(SimOptions::default(), Some(dir.path())).await;
    let started = Instant::now();
    for level in (20..=100).rev() {
        rig.player.set_level(&strip(6), level).unwrap();
        sleep(Duration::from_millis(5)).await;
    }
    rig.player.set_level(&strip(6), 37).unwrap();
    let dragged = started.elapsed();
    rig.volume_becomes(6, 37).await;
    sleep(Duration::from_millis(250)).await;

    let commands = rig.sim.commands();
    let last = format!("Function=SetVolume&Input={}&Value=37", key(6));
    assert_eq!(commands.last().unwrap().1, last);
    let most = dragged.as_millis() / 80 + 2;
    assert!(
        commands.len() as u128 <= most,
        "{} lệnh trong {dragged:?}",
        commands.len()
    );
    assert!(commands.len() > 3, "phải gửi cả trong lúc kéo");
    // vMix báo về theo thang biên độ, app đổi lại đúng vị trí fader.
    rig.vmix("fader ở 37", |v| v.inputs[5].volume == Some(37))
        .await;

    // Cả một lần kéo chỉ là một dòng nhật ký.
    rig.player.close();
    let file = std::fs::read_dir(dir.path()).unwrap().next().unwrap();
    let log = std::fs::read_to_string(file.unwrap().path()).unwrap();
    assert_eq!(
        log.matches("SetVolume").count(),
        2,
        "tên hàm và yêu cầu của một dòng: {log}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn off_and_on_returns_to_the_exact_level() {
    let rig = rig(SimOptions::default(), None).await;
    rig.open(|plan| plan.mixer.fade_ms = 200);
    rig.player.set_level(&strip(6), 63).unwrap();
    rig.volume_becomes(6, 63).await;
    rig.player.set_audible(&strip(6), false).unwrap();
    assert_eq!(rig.player.mixer().off, [format!("input:{}", key(6))]);
    rig.vmix("fader về 0", |v| v.inputs[5].volume == Some(0))
        .await;
    // Bật ngay hay để lâu cũng như nhau, và app vẫn nhớ là đang tắt.
    sleep(Duration::from_millis(2300)).await;
    assert_eq!(rig.player.mixer().off.len(), 1);
    rig.player.set_audible(&strip(6), true).unwrap();
    rig.vmix("về mức cũ", |v| v.inputs[5].volume == Some(63))
        .await;
    rig.expect(&[
        "SetVolume&Input=#06&Value=63",
        "SetVolumeFade&Input=#06&Value=0,200",
        "SetVolumeFade&Input=#06&Value=63,200",
    ])
    .await;
    // Không phải mute của vMix.
    rig.vmix("không mute", |v| v.inputs[5].muted == Some(false))
        .await;

    // Master và bus dùng hàm riêng.
    let bus = |bus| Strip::Bus { bus };
    rig.player.set_audible(&bus('M'), false).unwrap();
    rig.player.set_level(&bus('B'), 40).unwrap();
    rig.vmix("Master tắt, bus B ở 40", |v| {
        v.buses[0].volume == 0 && v.buses[2].volume == 40
    })
    .await;
    let missing = rig.player.set_level(&bus('G'), 40).unwrap_err();
    assert_eq!(
        missing.outcome,
        Outcome::MissingInput,
        "bus chưa gán thiết bị"
    );

    // Người khác nâng Master thẳng trong vMix thì app thôi coi là đang tắt.
    sleep(Duration::from_millis(2300)).await;
    rig.sim.change(|show| {
        let (fader, _) = show.buses.get_mut(&'M').unwrap();
        fader.set(Some("70"), false).unwrap();
    });
    rig.vmix("Master ở 70", |v| v.buses[0].volume == 70).await;
    timeout(Duration::from_secs(2), async {
        while !rig.player.mixer().off.is_empty() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    // Dải ở 0 mà không do app tắt thì không đoán mức để bật.
    rig.player.set_level(&strip(7), 0).unwrap();
    rig.vmix("input 7 ở 0", |v| v.inputs[6].volume == Some(0))
        .await;
    let unknown = rig.player.set_audible(&strip(7), true).unwrap_err();
    assert_eq!(unknown.outcome, Outcome::NoLevel);
}

#[tokio::test(flavor = "multi_thread")]
async fn groups_follow_their_members_by_key() {
    let rig = rig(SimOptions::default(), None).await;
    rig.open(|plan| {
        plan.mixer.fade_ms = 0;
        plan.mixer.groups = vec![VolumeGroup {
            id: "g".into(),
            name: "Khách mời".into(),
            // Input 9 không có tiếng, khóa cuối không có trong vMix: cả hai bị bỏ qua.
            members: vec![input(6), input(7), input(9), input(99)],
        }];
    });
    let group = Strip::Group { id: "g".into() };
    rig.player.set_level(&strip(6), 80).unwrap();
    rig.player.set_level(&strip(7), 40).unwrap();
    rig.vmix("mức ban đầu", |v| {
        v.inputs[5].volume == Some(80) && v.inputs[6].volume == Some(40)
    })
    .await;
    sleep(Duration::from_millis(1100)).await;
    // Đổi thứ tự trong vMix, số input đổi mà nhóm vẫn đúng người.
    rig.sim.change(|show| show.inputs.swap(5, 6));
    rig.connection.retry_now();
    rig.vmix("đã đổi chỗ", |v| v.inputs[5].key == key(7)).await;
    rig.player.set_level(&group, 40).unwrap();
    rig.volume_becomes(7, 40).await;
    rig.volume_becomes(6, 20).await;

    // Tắt riêng một người, kéo nhóm không làm người đó có tiếng lại.
    rig.player.set_audible(&strip(6), false).unwrap();
    rig.volume_becomes(7, 0).await;
    rig.player.set_level(&group, 80).unwrap();
    rig.volume_becomes(6, 40).await;
    assert_eq!(rig.volume(7), 0);
    rig.player.set_audible(&strip(6), true).unwrap();
    rig.volume_becomes(7, 80).await;

    rig.player.set_audible(&group, false).unwrap();
    rig.volume_becomes(6, 0).await;
    rig.volume_becomes(7, 0).await;
    rig.player.set_audible(&group, true).unwrap();
    rig.volume_becomes(6, 40).await;
    rig.volume_becomes(7, 80).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_fade_of_a_cue_never_fights_the_hand_on_the_fader() {
    let rig = rig(SimOptions::default(), None).await;
    // vMix giả lập kiểu khó nhất: đang fade thì bỏ qua lệnh đặt mức.
    rig.sim.change(|show| show.stubborn_fades = true);
    open_with_fade(&rig, vec![cut(6)], 500);
    rig.player.play(None).unwrap();
    // Input 6 được đưa về 0, cắt lên rồi fade tới 90. Đúng lúc đó người dùng kéo xuống 30.
    rig.vmix("đang fade", |v| v.program == Some(6)).await;
    rig.player.set_level(&strip(6), 30).unwrap();
    rig.volume_becomes(6, 30).await;
    sleep(Duration::from_millis(1500)).await;
    assert_eq!(rig.volume(6), 30, "{:?}", rig.sent());

    // Input đã tắt trong mixer thì cue không tự bật tiếng lại.
    rig.player.set_audible(&strip(7), false).unwrap();
    rig.volume_becomes(7, 0).await;
    rig.player.stop();
    open_with_fade(&rig, vec![cut(7)], 0);
    let before = rig.sent().len();
    rig.player.play(None).unwrap();
    rig.vmix("lên sóng", |v| v.program == Some(7)).await;
    sleep(Duration::from_millis(200)).await;
    assert_eq!(rig.sent()[before..], ["Cut&Input=#07"]);
    assert_eq!(rig.volume(7), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_volume_still_owed_gives_way_to_the_hand() {
    let rig = rig(SimOptions::default(), None).await;
    open_with_fade(&rig, vec![cut(6)], 100);
    rig.sim.stall(Some("SetVolumeFade"));
    rig.player.play(None).unwrap();
    rig.vmix("hình đã lên", |v| v.program == Some(6)).await;
    // Lệnh nâng tiếng mất hút, app đang nợ mức 90. Người dùng kéo tới 25.
    for _ in 0..200 {
        if !rig.player.view().problems.is_empty() {
            break;
        }
        sleep(Duration::from_millis(10)).await;
    }
    rig.player.set_level(&strip(6), 25).unwrap();
    rig.volume_becomes(6, 25).await;
    rig.sim.stall(None);
    sleep(Duration::from_millis(2500)).await;
    assert_eq!(rig.volume(6), 25, "{:?}", rig.sent());
    assert!(
        rig.player.view().problems.is_empty(),
        "hết nợ thì bỏ dấu lỗi"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_level_is_sent_again() {
    let rig = rig(SimOptions::default(), None).await;
    rig.sim.stall(Some("SetVolume"));
    rig.player.set_level(&strip(6), 55).unwrap();
    sleep(Duration::from_millis(300)).await;
    rig.sim.stall(None);
    rig.volume_becomes(6, 55).await;
    // Hỏng hẳn thì báo, không thử mãi.
    rig.sim.stall(Some("SetVolume"));
    rig.player.set_level(&strip(6), 80).unwrap();
    let mut mixer = rig.player.mixer_changes();
    let failed = mixer.wait_for(|m| m.problem.is_some());
    let failed = timeout(Duration::from_secs(9), failed).await.unwrap();
    assert_eq!(
        failed.unwrap().problem.as_ref().unwrap().outcome,
        Outcome::Unknown
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn levels_are_read_only_while_someone_watches() {
    let rig = rig(SimOptions::default(), None).await;
    let reader = LevelReader::spawn(&rig.connection, Duration::from_secs(1));
    let reads = || rig.sim.requests().get("GET /api/").copied().unwrap_or(0);
    let before = reads();
    sleep(Duration::from_millis(500)).await;
    assert!(reads() - before <= 1, "chưa ai xem thì không đọc");

    let mut watch = reader.watch();
    let heard = watch.latest.wait_for(|l| l.inputs.contains_key(&key(1)));
    let levels = timeout(Duration::from_secs(2), heard).await.unwrap();
    let levels = levels.unwrap().clone();
    assert!(levels.buses[&'M'].iter().any(|l| (1..=1000).contains(l)));
    assert!(
        !levels.inputs.contains_key(&key(3)),
        "input tắt tiếng thì im"
    );
    assert!(levels.time_a.starts_with("2026-12-28T"));
    drop(watch);
    sleep(Duration::from_millis(250)).await;
    let after = reads();
    sleep(Duration::from_millis(500)).await;
    assert!(reads() - after <= 1);
}
