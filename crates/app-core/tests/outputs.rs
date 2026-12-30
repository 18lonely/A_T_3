//! Đầu ra (F-20): trạng thái theo vMix, bấm hai lần không làm ngược lại, chọn nguồn.

mod common;

use std::time::Duration;

use app_core::{MockInfo, Outcome, OutputId, OutputSource, Phase, Sending, Switch};
use common::{key, rig};
use tokio::time::sleep;
use vmix_sim::SimOptions;

const FTB: Switch = Switch::FadeToBlack;

#[tokio::test(flavor = "multi_thread")]
async fn switches_follow_vmix_and_never_flip_back() {
    let rig = rig(SimOptions::default(), None).await;
    let one = Switch::Streaming { stream: Some(1) };
    let two = Switch::Streaming { stream: Some(2) };
    let all = Switch::Streaming { stream: None };
    rig.player
        .set_switch(Switch::Recording, true)
        .await
        .unwrap();
    rig.vmix("đang ghi", |v| v.recording).await;
    rig.player.set_switch(two, true).await.unwrap();
    rig.vmix("luồng 2 phát", |v| v.streams == [false, true, false])
        .await;
    rig.player.set_switch(all, false).await.unwrap();
    rig.vmix("tắt mọi luồng", |v| !v.streaming && !v.streams[1])
        .await;
    rig.player.set_switch(one, true).await.unwrap();
    for switch in [Switch::External, Switch::MultiCorder, Switch::Fullscreen] {
        rig.player.set_switch(switch, true).await.unwrap();
    }
    rig.vmix("mọi thứ bật", |v| {
        v.external && v.multi_corder && v.fullscreen && v.streams[0]
    })
    .await;
    rig.expect(&[
        "StartRecording",
        "StartStreaming&Value=1",
        "StopStreaming",
        "StartStreaming&Value=0",
        "StartExternal",
        "StartMultiCorder",
        "FullscreenOn",
    ])
    .await;

    // Hai người cùng bật FTB: vMix chỉ có lệnh đảo, nên chỉ được gửi một lần.
    let (a, b) = tokio::join!(
        rig.player.set_switch(FTB, true),
        rig.player.set_switch(FTB, true)
    );
    a.unwrap();
    b.unwrap();
    rig.vmix("đen", |v| v.fade_to_black).await;
    assert_eq!(rig.sent()[7..], ["FadeToBlack"]);
    // Tắt ngay sau đó thì vẫn tắt được.
    rig.player.set_switch(FTB, false).await.unwrap();
    rig.vmix("hết đen", |v| !v.fade_to_black).await;

    // Người khác bật ghi trong vMix thì app biết, và lệnh bật thêm không gửi gì.
    rig.player
        .set_switch(Switch::Recording, false)
        .await
        .unwrap();
    rig.vmix("dừng ghi", |v| !v.recording).await;
    sleep(Duration::from_millis(2100)).await;
    rig.sim.call("StartRecording", None).unwrap();
    rig.vmix("ghi từ vMix", |v| v.recording).await;
    let before = rig.sent().len();
    rig.player
        .set_switch(Switch::Recording, true)
        .await
        .unwrap();
    assert_eq!(rig.sent().len(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_stream_start_does_not_hold_back_the_show() {
    let rig = rig(SimOptions::default(), None).await;
    rig.sim.stall(Some("StartStreaming"));
    let player = rig.player.clone();
    let stream = Switch::Streaming { stream: None };
    let slow = tokio::spawn(async move { player.set_switch(stream, true).await });
    sleep(Duration::from_millis(50)).await;
    let started = std::time::Instant::now();
    rig.player.toggle_overlay(1).await.unwrap();
    assert!(
        started.elapsed() < Duration::from_millis(400),
        "{:?}",
        started.elapsed()
    );
    // Không rõ kết quả thì báo, và không tự gửi lại (BR-38).
    assert_eq!(slow.await.unwrap().unwrap_err().outcome, Outcome::Unknown);
    let starts = rig.sent().iter().filter(|c| *c == "StartStreaming").count();
    assert_eq!(starts, 1);
}

/// vMix thật trả lời "completed" rồi chỉ mở hộp Recording Setup. Không được để người dùng tưởng đang ghi.
#[tokio::test(flavor = "multi_thread")]
async fn says_so_when_vmix_accepts_but_does_not_record() {
    let rig = rig(SimOptions::default(), None).await;
    rig.sim.change(|show| show.needs_setup = true);
    let error = rig.player.set_switch(Switch::Recording, true).await;
    assert_eq!(error.unwrap_err().outcome, Outcome::NotStarted);
    assert!(!rig.player.is_on(Switch::Recording));
    rig.sim.change(|show| show.needs_setup = false);
    rig.player
        .set_switch(Switch::Recording, true)
        .await
        .unwrap();
    assert!(rig.player.is_on(Switch::Recording));
}

#[tokio::test(flavor = "multi_thread")]
async fn outputs_take_any_source() {
    let rig = rig(SimOptions::default(), None).await;
    let set = |output, source| rig.player.set_output(output, source);
    let input = OutputSource::Input { key: key(5) };
    set(OutputId::Output2, OutputSource::MultiView)
        .await
        .unwrap();
    set(OutputId::Output4, OutputSource::Mix { mix: 3 })
        .await
        .unwrap();
    set(OutputId::External2, OutputSource::Replay)
        .await
        .unwrap();
    set(OutputId::Fullscreen2, input).await.unwrap();
    rig.expect(&[
        "SetOutput2&Value=MultiView",
        "SetOutput4&Value=Mix&Mix=3",
        "SetOutputExternal2&Value=Replay",
        "SetOutputFullscreen2&Input=#05&Value=Input",
    ])
    .await;
    // Phải thấy ngay, dù vMix không đẩy sự kiện nào cho việc này.
    let at = std::time::Instant::now();
    rig.vmix("nguồn mới", |v| {
        let of = |kind: &str, number| {
            let output = v
                .outputs
                .iter()
                .find(|o| o.kind == kind && o.number == number);
            output.map(|o| (o.source.as_str(), o.mix, o.input))
        };
        // External 2 của vMix 30 chính là Output 2, nên lệnh sau thắng.
        of("output", 2) == Some(("Replay", None, None))
            && of("output", 4) == Some(("Mix", Some(3), None))
            && of("fullscreen", 2) == Some(("Input", None, Some(5)))
            && of("external", 2).is_none()
    })
    .await;
    assert!(at.elapsed() < Duration::from_secs(1));
    let gone = OutputSource::Input { key: key(99) };
    let error = set(OutputId::Output3, gone).await.unwrap_err();
    assert_eq!(error.outcome, Outcome::MissingInput);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_leaves_when_locked_or_mocked() {
    let real = SimOptions {
        pose_as_real: true,
        ..Default::default()
    };
    let rig = rig(real, None).await;
    let strip = app_core::Strip::Bus { bus: 'M' };
    let check = async |outcome| {
        let ftb = rig.player.set_switch(FTB, true).await.unwrap_err();
        let source = rig
            .player
            .set_output(OutputId::Output2, OutputSource::Preview);
        let level = rig.player.set_level(&strip, 10).unwrap_err();
        let mute = rig.player.set_audible(&strip, false).unwrap_err();
        assert_eq!(ftb.outcome, outcome);
        assert_eq!(source.await.unwrap_err().outcome, outcome);
        assert_eq!((level.outcome, mute.outcome), (outcome, outcome));
    };
    assert_eq!(rig.player.view().sending, Sending::Locked);
    check(Outcome::Locked).await;
    let state = rig.connection.view().borrow().vmix.clone().unwrap();
    let info = MockInfo {
        name: "m".into(),
        saved_at: 0,
    };
    rig.connection.show_mock(info, state);
    rig.view("Mock Mode", |v| v.phase == Phase::Mock).await;
    check(Outcome::Mock).await;
    sleep(Duration::from_millis(200)).await;
    assert_eq!(rig.sent(), [""; 0], "không một lệnh nào được ra ngoài");
}
