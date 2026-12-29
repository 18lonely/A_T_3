//! Replay nhanh và bàn replay (F-21, F-22).

mod common;

use std::time::Duration;

use app_core::{Outcome, ReplayCommand as C, Source, Switch};
use common::{Rig, rig};
use tokio::time::sleep;
use vmix::ReplayChannel;
use vmix_sim::SimOptions;

async fn desk() -> Rig {
    let options = SimOptions {
        version: "30.0.0.12".into(),
        ..Default::default()
    };
    rig(options, None).await
}

const QUICK: C = C::Quick {
    camera: 3,
    seconds: 10,
};

#[tokio::test(flavor = "multi_thread")]
async fn quick_replay_runs_three_steps_80_ms_apart() {
    let rig = desk().await;
    // Chưa ghi thì khóa, không gửi gì (BR-31).
    let refused = rig.player.replay(QUICK).await.unwrap_err();
    assert_eq!(refused.outcome, Outcome::NotRecording);
    assert!(rig.sent().is_empty());

    rig.player.replay(C::Rec(true)).await.unwrap();
    // Bấm ngay sau khi bật ghi cũng được, không phải chờ vMix báo lại.
    rig.player.replay(QUICK).await.unwrap();
    rig.expect(&[
        "ReplayStartRecording",
        "ReplayACamera3",
        "ReplayMarkInOutLive&Value=10",
        "ReplayPlayLastEventToOutput&Channel=A",
    ])
    .await;
    let at: Vec<_> = rig.sim.commands().iter().map(|(at, _)| *at).collect();
    for pair in at[1..].windows(2) {
        let gap = pair[1] - pair[0];
        assert!(gap >= Duration::from_millis(75), "{gap:?}");
    }
    rig.vmix("góc 3 ở kênh A", |v| {
        v.replay
            .as_ref()
            .is_some_and(|r| r.camera_a == 3 && r.recording)
    })
    .await;
    rig.player.replay(C::Stop).await.unwrap();
    rig.sim.change(|show| assert_eq!(show.replay.playing, None));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_step_stops_the_quick_replay() {
    let rig = desk().await;
    rig.player.replay(C::Rec(true)).await.unwrap();
    // Có người dừng ghi trong vMix, app chưa kịp biết: bước đánh dấu lỗi thì không phát gì.
    rig.sim.change(|show| show.replay.recording = false);
    let failed = rig.player.replay(QUICK).await.unwrap_err();
    assert_eq!(failed.outcome, Outcome::Rejected);
    sleep(Duration::from_millis(200)).await;
    assert_eq!(rig.sent().last().unwrap(), "ReplayMarkInOutLive&Value=10");
}

#[tokio::test(flavor = "multi_thread")]
async fn quick_replay_does_not_hold_back_a_cut() {
    let rig = desk().await;
    rig.player.replay(C::Rec(true)).await.unwrap();
    let player = rig.player.clone();
    let quick = tokio::spawn(async move { player.replay(QUICK).await });
    sleep(Duration::from_millis(20)).await;
    rig.player.toggle_overlay(1).await.unwrap();
    quick.await.unwrap().unwrap();
    let sent = rig.sent();
    let place = |name: &str| sent.iter().position(|c| c.starts_with(name)).unwrap();
    assert!(place("OverlayInput1") < place("ReplayPlayLast"), "{sent:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_desk_drives_channels_angles_and_speed() {
    let rig = desk().await;
    for command in [
        C::Chb,
        C::Cam(16),
        C::Speed(1),
        C::SpeedStep(20),
        C::SpeedStep(5),
    ] {
        rig.player.replay(command).await.unwrap();
    }
    rig.expect(&[
        "ReplaySelectChannelB",
        "ReplayCamera16",
        "ReplaySetSpeed&Value=0.05",
        "ReplaySetSpeed&Value=0.25",
        "ReplaySetSpeed&Value=0.3",
    ])
    .await;
    rig.vmix("kênh B, góc 16, 30%", |v| {
        let r = v.replay.as_ref().unwrap();
        (r.channel, r.camera_b, r.speed_b) == (ReplayChannel::B, 16, 30)
    })
    .await;
    rig.player.replay(C::Quad(Some(true))).await.unwrap();
    rig.vmix("Quad View", |v| {
        v.replay.as_ref().unwrap().quad == Some(true)
    })
    .await;
    // Đọc lại XML không được làm mất Quad View, vì XML không có phần này.
    rig.player.replay(C::Swap).await.unwrap();
    rig.vmix("đã đổi kênh", |v| {
        v.replay.as_ref().unwrap().camera_a == 16
    })
    .await;
    let view = rig.connection.view().borrow().clone();
    assert_eq!(
        view.vmix.as_ref().unwrap().replay.as_ref().unwrap().quad,
        Some(true)
    );
    let before = rig.sent().len();
    let rest = [
        C::Cha,
        C::Chab,
        C::Live,
        C::Recorded,
        C::Now,
        C::UpdSpeed,
        C::Rew(5),
        C::Ff(99),
        C::Jog(-3),
        C::Jog(0),
        C::Backward,
        C::Forward,
        C::PlayPause,
        C::MarkIn,
        C::MarkOut,
        C::MarkCancel,
        C::Rec(true),
        C::MarkInOut(20),
        C::Prev,
        C::Next,
        C::PlaySel,
        C::PlaySelOut,
        C::PlayLastOut,
        C::Quad(None),
        C::Rec(false),
    ];
    for command in rest {
        rig.player
            .replay(command)
            .await
            .unwrap_or_else(|e| panic!("{command:?}: {e:?}"));
    }
    let sent = rig.sent();
    assert_eq!(
        sent.len() - before,
        rest.len() - 1,
        "jog 0 khung thì không gửi"
    );
    assert!(sent.contains(&"ReplayFastForward&Value=30".into()));
    assert!(sent.contains(&"ReplayJumpFrames&Value=-3".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn letting_go_of_the_shuttle_pauses() {
    let rig = desk().await;
    rig.player.replay(C::Speed(60)).await.unwrap();
    for step in [1, 1, 1, 5, -3] {
        rig.player.replay(C::Shuttle(step)).await.unwrap();
    }
    rig.player.replay(C::Shuttle(0)).await.unwrap();
    rig.player.replay(C::Shuttle(0)).await.unwrap();
    rig.expect(&[
        "ReplaySetSpeed&Value=0.6",
        "ReplaySetSpeed&Value=0.25",
        "ReplayPlayForward",
        "ReplayFastForward&Value=5",
        "ReplaySetSpeed&Value=1",
        "ReplayPlayBackward",
        "ReplayPause",
        "ReplaySetSpeed&Value=0.6",
    ])
    .await;

    // Máy tính bảng đang giữ thì rớt mạng: app tự thả sau 1 giây.
    let tablet = rig.player.by(Source::Tablet);
    tablet.replay(C::Shuttle(2)).await.unwrap();
    let paused = || {
        let mut paused = false;
        rig.sim
            .change(|show| paused = show.replay.playing.is_none());
        paused
    };
    assert!(!paused());
    // Còn gửi đều thì còn chạy.
    for _ in 0..5 {
        sleep(Duration::from_millis(300)).await;
        tablet.replay(C::Shuttle(2)).await.unwrap();
        assert!(!paused());
    }
    sleep(Duration::from_millis(1600)).await;
    assert!(paused(), "{:?}", rig.sent());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_show_without_replay_says_so() {
    let rig = desk().await;
    rig.sim.change(|show| {
        show.inputs.remove(9);
    });
    rig.connection.retry_now();
    rig.vmix("không còn Replay", |v| v.replay.is_none()).await;
    for command in [C::Live, QUICK, C::Rec(true)] {
        let error = rig.player.replay(command).await.unwrap_err();
        assert_eq!(error.outcome, Outcome::NoReplay, "{command:?}");
    }
    let rec = rig.player.set_switch(Switch::ReplayRecording, true).await;
    assert_eq!(rec.unwrap_err().outcome, Outcome::NoReplay);
}
