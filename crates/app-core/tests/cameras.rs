//! Camera PTZ với camera giả lập và vMix giả lập trên loopback (F-23, BR-25, BR-36).

mod common;

use std::time::{Duration, Instant};

use app_core::{
    CameraLight, CameraLink, CameraPreset, CameraState, MockInfo, Outcome, Ptz, PtzCamera,
    PtzCommand, PtzMove, PtzSetup, Source, ViscaWire,
};
use common::{Rig, input, key, rig};
use device_sim::{DeviceSim, Ports, Wire};
use tokio::time::sleep;
use vmix::Tally;
use vmix_sim::SimOptions;

const LIMIT: Duration = Duration::from_millis(500);

struct Studio {
    rig: Rig,
    devices: DeviceSim,
    ptz: Ptz,
    dir: tempfile::TempDir,
}

fn visca(id: &str, wire: ViscaWire, port: u16) -> PtzCamera {
    PtzCamera {
        id: id.into(),
        name: id.into(),
        link: CameraLink::Visca {
            wire,
            host: "127.0.0.1".into(),
            port,
            address: 1,
            first_preset: 0,
        },
        speed: 100,
        presets: Vec::new(),
        light: CameraLight::Follow,
        tally_input: None,
        green: false,
        track: Default::default(),
    }
}

async fn studio() -> Studio {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("logs");
    let rig = rig(SimOptions::default(), Some(&logs)).await;
    let devices = DeviceSim::start(Ports::default()).unwrap();
    let limit = Duration::from_millis(600);
    let ptz = Ptz::spawn(&rig.player, &rig.connection, Some(dir.path()), limit);
    let qua_vmix = PtzCamera {
        link: CameraLink::Vmix {
            input: Some(input(3)),
        },
        ..visca("vmix", ViscaWire::Tcp, 1)
    };
    ptz.set_setup(PtzSetup {
        cameras: vec![
            visca("sony", ViscaWire::Sony, devices.ports.sony),
            visca("udp", ViscaWire::Udp, devices.ports.udp),
            visca("tcp", ViscaWire::Tcp, devices.ports.tcp),
            qua_vmix,
        ],
    });
    let studio = Studio {
        rig,
        devices,
        ptz,
        dir,
    };
    for id in ["sony", "udp", "tcp", "vmix"] {
        studio.state(id, CameraState::Ready).await;
    }
    studio
}

fn hold(sequence: u64, pan: f32, tilt: f32, zoom: f32) -> PtzMove {
    PtzMove {
        holder: "máy 1".into(),
        seq: Some(sequence),
        pan,
        tilt,
        zoom,
        focus: 0.0,
    }
}

impl Studio {
    async fn wait(&self, what: &str, mut check: impl FnMut(&Self) -> bool) {
        let started = Instant::now();
        while !check(self) {
            assert!(
                started.elapsed() < Duration::from_secs(8),
                "không thấy: {what}"
            );
            sleep(Duration::from_millis(5)).await;
        }
    }

    async fn state(&self, id: &str, wanted: CameraState) {
        let what = format!("{id} {wanted:?}");
        self.wait(&what, |s| {
            let view = s.ptz.view();
            let camera = view.cameras.iter().find(|c| c.id == id);
            camera.is_some_and(|c| c.state == wanted)
        })
        .await;
    }

    /// Các gói một camera đã nhận, bỏ câu hỏi thăm định kỳ và bỏ khung của Sony.
    fn packets(&self, wire: Wire) -> Vec<String> {
        let name = wire.name();
        let all = self.devices.hex(name).into_iter();
        let bare = all.map(|line| match wire {
            Wire::Sony => line[24..].to_owned(),
            _ => line,
        });
        bare.filter(|line| line != "81 09 00 02 FF" && line != "01")
            .collect()
    }

    fn vmix_moving(&self) -> bool {
        let mut moving = false;
        self.rig
            .sim
            .change(|show| moving = show.ptz.get(&key(3)).is_some_and(|p| p.moving()));
        moving
    }

    fn moving(&self, id: &str) -> bool {
        match id {
            "sony" => self.devices.camera(Wire::Sony, |c| c.moving()),
            "udp" => self.devices.camera(Wire::Udp, |c| c.moving()),
            "tcp" => self.devices.camera(Wire::Tcp, |c| c.moving()),
            _ => self.vmix_moving(),
        }
    }

    fn log(&self) -> String {
        let logs = std::fs::read_dir(self.dir.path().join("logs")).unwrap();
        let files = logs.map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap());
        files.collect()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn hold_moves_and_release_stops_on_every_wire() {
    let studio = studio().await;
    for (id, wire) in [("sony", Wire::Sony), ("udp", Wire::Udp), ("tcp", Wire::Tcp)] {
        let ptz = &studio.ptz;
        ptz.hold(Some(id), Source::App, hold(1, 1.0, 0.0, 0.0))
            .unwrap();
        studio.wait("quay phải", |s| s.moving(id)).await;
        ptz.hold(Some(id), Source::App, hold(2, 0.0, 0.0, 0.0))
            .unwrap();
        studio.wait("dừng", |s| !s.moving(id)).await;
        ptz.hold(Some(id), Source::App, hold(3, -0.5, 0.5, 1.0))
            .unwrap();
        studio
            .wait("zoom", |s| s.devices.camera(wire, |c| c.zoom == 8))
            .await;
        ptz.hold(Some(id), Source::App, hold(4, 0.0, 0.0, 0.0))
            .unwrap();
        studio.wait("dừng hẳn", |s| !s.moving(id)).await;
        // Chờ thêm để thấy không có gói thừa nào.
        sleep(Duration::from_millis(250)).await;
        assert_eq!(
            studio.packets(wire),
            [
                "81 01 06 01 18 01 02 03 FF",
                "81 01 06 01 01 01 03 03 FF",
                "81 01 06 01 0C 0A 01 01 FF",
                "81 01 04 07 27 FF",
                "81 01 06 01 01 01 03 03 FF",
                "81 01 04 07 00 FF",
            ],
            "{id}"
        );
    }
    // Khung của Sony: đặt lại số thứ tự một lần, rồi tăng đều từ 1.
    let frames = studio.devices.hex("sony");
    assert_eq!(frames[0], "02 00 00 01 00 00 00 00 01");
    for (index, frame) in frames.iter().enumerate().skip(1) {
        let kind = if frame.ends_with("09 00 02 FF") {
            "01 10"
        } else {
            "01 00"
        };
        assert!(frame.starts_with(kind), "{frame}");
        assert_eq!(frame[12..23], format!("00 00 00 {index:02X}"), "{frame}");
    }
}

/// Mất nguồn điều khiển khi đang giữ: không có tin "thả tay" nào, camera vẫn phải dừng trong 500 ms.
#[tokio::test(flavor = "multi_thread")]
async fn losing_the_controller_stops_the_camera_in_time() {
    let studio = studio().await;
    let ids = ["sony", "udp", "tcp", "vmix"];
    for round in 0..3u64 {
        let mut last = Instant::now();
        // Giữ gần một giây như người thật, nhắc lại mỗi 120 ms.
        for beat in 0..8 {
            for id in ids {
                let order = hold(round * 100 + beat + 1, 1.0, 0.0, 0.0);
                studio.ptz.hold(Some(id), Source::Tablet, order).unwrap();
            }
            last = Instant::now();
            sleep(Duration::from_millis(120)).await;
            if beat > 0 {
                for id in ids {
                    assert!(studio.moving(id), "{id} phải còn quay ở nhịp {beat}");
                }
            }
        }
        let mut stopped = [None; 4];
        while stopped.iter().any(Option::is_none) {
            for (at, id) in stopped.iter_mut().zip(ids) {
                if at.is_none() && !studio.moving(id) {
                    *at = Some(last.elapsed());
                }
            }
            assert!(last.elapsed() < Duration::from_secs(2), "{stopped:?}");
            sleep(Duration::from_millis(1)).await;
        }
        println!("dừng sau {stopped:?}");
        for (at, id) in stopped.iter().zip(ids) {
            assert!(at.unwrap() < LIMIT, "{id} dừng sau {at:?}");
        }
    }
    studio
        .wait("nhật ký", |s| s.log().matches("letGo").count() >= 12)
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_late_keep_alive_does_not_restart_the_camera() {
    let studio = studio().await;
    let send = |seq, pan| {
        let order = hold(seq, pan, 0.0, 0.0);
        studio.ptz.hold(Some("tcp"), Source::Tablet, order).unwrap();
    };
    send(1, 1.0);
    studio.wait("quay", |s| s.moving("tcp")).await;
    send(5, 0.0);
    studio.wait("dừng", |s| !s.moving("tcp")).await;
    send(3, 1.0);
    send(4, 1.0);
    sleep(Duration::from_millis(300)).await;
    assert!(!studio.moving("tcp"));
}

/// Gói dừng bị mất, camera bận, hoặc camera nhận mà im: phải gửi lại tới khi dừng.
#[tokio::test(flavor = "multi_thread")]
async fn a_lost_stop_is_sent_again() {
    let studio = studio().await;
    for (id, wire) in [("sony", Wire::Sony), ("udp", Wire::Udp), ("tcp", Wire::Tcp)] {
        let ptz = &studio.ptz;
        for (step, trouble) in ["mất gói", "đang bận"].into_iter().enumerate() {
            let base = step as u64 * 10;
            ptz.hold(Some(id), Source::App, hold(base + 1, 1.0, 0.0, 0.0))
                .unwrap();
            studio.wait("quay", |s| s.moving(id)).await;
            sleep(Duration::from_millis(30)).await;
            studio.devices.camera(wire, |c| match step {
                0 => c.lose = 2,
                _ => c.busy = 2,
            });
            let released = Instant::now();
            ptz.hold(Some(id), Source::App, hold(base + 2, 0.0, 0.0, 0.0))
                .unwrap();
            studio.wait("dừng", |s| !s.moving(id)).await;
            assert!(
                released.elapsed() < LIMIT,
                "{id} {trouble}: {:?}",
                released.elapsed()
            );
        }
    }
}

/// Thả quay và zoom cùng lúc mà chỉ mất một trong hai gói dừng. VISCA trần không đánh số gói,
/// nên trả lời của gói tới nơi không được hiểu nhầm là của gói đã mất.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_to_one_stop_does_not_hide_the_loss_of_another() {
    let studio = studio().await;
    for (id, wire) in [("sony", Wire::Sony), ("udp", Wire::Udp), ("tcp", Wire::Tcp)] {
        let ptz = &studio.ptz;
        for round in 0..5u64 {
            ptz.hold(Some(id), Source::App, hold(round * 10 + 1, 1.0, 0.0, 1.0))
                .unwrap();
            studio
                .wait("quay và zoom", |s| {
                    s.devices.camera(wire, |c| c.pan != 0 && c.zoom != 0)
                })
                .await;
            sleep(Duration::from_millis(30)).await;
            studio.devices.camera(wire, |c| c.lose = 1);
            let released = Instant::now();
            ptz.hold(Some(id), Source::App, hold(round * 10 + 2, 0.0, 0.0, 0.0))
                .unwrap();
            while studio.moving(id) {
                assert!(released.elapsed() < LIMIT, "{id} vẫn quay sau {LIMIT:?}");
                sleep(Duration::from_millis(2)).await;
            }
        }
        // Không gửi lệnh dừng mãi.
        sleep(Duration::from_millis(600)).await;
        let sent = studio.packets(wire).len();
        sleep(Duration::from_millis(700)).await;
        assert_eq!(studio.packets(wire).len(), sent, "{id} vẫn còn gửi");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_reaches_a_camera_that_was_cut_off_while_moving() {
    let studio = studio().await;
    studio
        .ptz
        .hold(Some("tcp"), Source::App, hold(1, 0.0, 1.0, 0.0))
        .unwrap();
    studio.wait("quay lên", |s| s.moving("tcp")).await;
    // Rút dây mạng khi đang giữ, rồi thả tay lúc camera còn chưa có mạng (TC-09).
    studio.devices.camera(Wire::Tcp, |c| c.off = true);
    sleep(Duration::from_millis(100)).await;
    studio
        .ptz
        .hold(Some("tcp"), Source::App, hold(2, 0.0, 0.0, 0.0))
        .unwrap();
    sleep(Duration::from_millis(600)).await;
    assert!(
        studio.moving("tcp"),
        "camera giả lập còn quay vì chưa nhận gì"
    );
    let view = studio.ptz.view();
    let camera = view.cameras.iter().find(|c| c.id == "tcp").unwrap();
    assert!(camera.moving, "bảng vẫn báo lệnh dừng chưa tới");
    assert_ne!(camera.state, CameraState::Ready);
    studio.devices.camera(Wire::Tcp, |c| c.off = false);
    studio
        .wait("dừng khi có mạng lại", |s| !s.moving("tcp"))
        .await;
    studio.state("tcp", CameraState::Ready).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_silent_camera_does_not_hold_back_another() {
    let studio = studio().await;
    studio.devices.camera(Wire::Sony, |c| c.mute = true);
    studio.state("sony", CameraState::Silent).await;
    let slow = studio.ptz.clone();
    let slow = tokio::spawn(async move {
        slow.command(Some("sony"), Source::App, PtzCommand::Home)
            .await
    });
    let started = Instant::now();
    studio
        .ptz
        .command(Some("tcp"), Source::App, PtzCommand::Home)
        .await
        .unwrap();
    assert!(started.elapsed() < Duration::from_millis(300));
    let failed = slow.await.unwrap().unwrap_err();
    assert_eq!(failed.outcome, Outcome::DeviceSilent);
    studio.devices.camera(Wire::Sony, |c| c.mute = false);
    studio.state("sony", CameraState::Ready).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn presets_home_and_focus() {
    let studio = studio().await;
    let ptz = &studio.ptz;
    let run = |id: &'static str, command| ptz.command(Some(id), Source::App, command);
    let store = |number, create| PtzCommand::Store { number, create };
    for command in [
        PtzCommand::Home,
        store(2, false),
        PtzCommand::Preset(8),
        PtzCommand::FocusAuto,
    ] {
        run("udp", command).await.unwrap();
    }
    assert_eq!(
        studio.packets(Wire::Udp),
        [
            "81 01 06 04 FF",
            "81 01 04 3F 01 01 FF",
            "81 01 04 3F 02 07 FF",
            "81 01 04 38 02 FF",
        ]
    );
    // Lấy nét tay: tắt tự lấy nét trước, nếu không camera từ chối.
    let near = PtzMove {
        focus: -1.0,
        ..hold(1, 0.0, 0.0, 0.0)
    };
    ptz.hold(Some("udp"), Source::App, near).unwrap();
    studio
        .wait("nét gần", |s| {
            s.devices.camera(Wire::Udp, |c| c.focus == -8)
        })
        .await;
    ptz.hold(Some("udp"), Source::App, hold(2, 0.0, 0.0, 0.0))
        .unwrap();
    studio.wait("dừng nét", |s| !s.moving("udp")).await;

    for bad in [0, 9] {
        let error = run("udp", PtzCommand::Preset(bad)).await.unwrap_err();
        assert_eq!(error.outcome, Outcome::NotSaved);
    }
    let error = ptz.command(Some("x"), Source::App, PtzCommand::Home).await;
    assert_eq!(error.unwrap_err().outcome, Outcome::NoCamera);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_vmix_camera_keeps_presets_as_virtual_inputs() {
    let studio = studio().await;
    let ptz = &studio.ptz;
    let run = |command| ptz.command(Some("vmix"), Source::App, command);
    let store = |create| PtzCommand::Store { number: 3, create };
    let count = || {
        let view = studio.rig.connection.view().borrow().clone();
        view.vmix.as_ref().unwrap().inputs.len()
    };
    let before = count();
    let empty = run(PtzCommand::Preset(3)).await.unwrap_err();
    assert_eq!(empty.outcome, Outcome::NotSaved);
    // Tạo input mới trong vMix thì phải hỏi trước, và chưa gửi gì.
    let asked = run(store(false)).await.unwrap_err();
    assert_eq!(asked.outcome, Outcome::WillCreateInput);
    assert!(studio.rig.sent().is_empty());

    run(PtzCommand::Home).await.unwrap();
    run(store(true)).await.unwrap();
    assert_eq!(count(), before + 1);
    let made = key(before as u32 + 1);
    let saved = ptz.setup().cameras[3].presets.clone();
    assert_eq!(saved[0].number, 3);
    assert_eq!(saved[0].input.as_ref().unwrap().key, made);
    assert!(ptz.view().cameras[3].presets[2].saved);
    // Đã có input ảo thì gọi và ghi đè, không tạo thêm.
    run(PtzCommand::Preset(3)).await.unwrap();
    run(store(false)).await.unwrap();
    let sent = studio.rig.sent();
    let made = made.replace(common::KEY, "#");
    assert_eq!(
        sent,
        [
            "PTZHome&Input=#03".to_owned(),
            "PTZCreateVirtualInput&Input=#03".to_owned(),
            format!("PTZMoveToVirtualInputPosition&Input={made}"),
            format!("PTZUpdateVirtualInput&Input={made}"),
        ]
    );
    // Người dùng xóa input ảo trong vMix: preset trở về chưa lưu.
    studio.rig.sim.change(|show| {
        show.inputs.pop();
    });
    studio.rig.connection.retry_now();
    studio
        .rig
        .vmix("đã xóa", |v| v.inputs.len() == before)
        .await;
    let gone = run(PtzCommand::Preset(3)).await.unwrap_err();
    assert_eq!(gone.outcome, Outcome::NotSaved);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hung_vmix_still_gets_the_stop_in_time() {
    let studio = studio().await;
    let ptz = &studio.ptz;
    let send = |seq, pan| ptz.hold(Some("vmix"), Source::App, hold(seq, pan, 0.0, 0.0));
    send(1, 1.0).unwrap();
    studio.wait("quay", |s| s.moving("vmix")).await;
    // vMix nhận lệnh quay rồi treo. Lệnh dừng không được chờ lệnh đó.
    studio.rig.sim.stall(Some("PTZMoveLeft"));
    send(2, -1.0).unwrap();
    sleep(Duration::from_millis(80)).await;
    let released = Instant::now();
    send(3, 0.0).unwrap();
    studio.wait("dừng", |s| !s.moving("vmix")).await;
    assert!(released.elapsed() < Duration::from_millis(200));
    // Lệnh treo mà chạy muộn thì vẫn có lệnh dừng nữa ở phía sau.
    sleep(Duration::from_millis(900)).await;
    assert_eq!(studio.rig.sent().last().unwrap(), "PTZMoveStop&Input=#03");
}

/// BR-25: vào Mock Mode thì camera dừng trước, sau đó không còn gói nào ra ngoài.
#[tokio::test(flavor = "multi_thread")]
async fn mock_mode_stops_cameras_then_sends_nothing() {
    let studio = studio().await;
    let ptz = &studio.ptz;
    for id in ["sony", "udp", "tcp", "vmix"] {
        ptz.hold(Some(id), Source::App, hold(1, 1.0, 1.0, 1.0))
            .unwrap();
    }
    for id in ["sony", "udp", "tcp", "vmix"] {
        studio.wait("quay", |s| s.moving(id)).await;
    }
    ptz.leave(LIMIT).await;
    for id in ["sony", "udp", "tcp", "vmix"] {
        assert!(!studio.moving(id), "{id}");
    }
    let state = studio.rig.connection.view().borrow().vmix.clone().unwrap();
    let info = MockInfo {
        name: "thử".into(),
        saved_at: 0,
    };
    studio.rig.connection.show_mock(info, state);
    studio.state("sony", CameraState::Mock).await;
    studio.state("vmix", CameraState::Mock).await;
    sleep(Duration::from_millis(100)).await;
    let before = (studio.devices.seen().len(), studio.rig.sent().len());
    for id in ["sony", "udp", "tcp", "vmix"] {
        let refused = ptz.hold(Some(id), Source::App, hold(9, 1.0, 0.0, 0.0));
        assert_eq!(refused.unwrap_err().outcome, Outcome::Mock);
        let refused = ptz.command(Some(id), Source::App, PtzCommand::Home).await;
        assert_eq!(refused.unwrap_err().outcome, Outcome::Mock);
        let light = PtzCommand::Light(CameraLight::On);
        ptz.command(Some(id), Source::App, light).await.unwrap();
    }
    // Lâu hơn cả nhịp hỏi thăm định kỳ.
    sleep(Duration::from_millis(3500)).await;
    let after = (studio.devices.seen().len(), studio.rig.sent().len());
    assert_eq!(before, after, "Mock Mode vẫn gửi");
}

/// Chốt: camera ngoài máy này không nhận được gì, và người dùng được nói lý do.
#[tokio::test(flavor = "multi_thread")]
async fn cameras_elsewhere_are_locked() {
    let studio = studio().await;
    let far = |id: &str, host: &str| {
        let mut camera = visca(id, ViscaWire::Tcp, 5678);
        if let CameraLink::Visca { host: place, .. } = &mut camera.link {
            *place = host.into();
        }
        camera
    };
    let empty = PtzCamera {
        link: CameraLink::Vmix { input: None },
        ..far("trống", "")
    };
    studio.ptz.set_setup(PtzSetup {
        cameras: vec![far("xa", "192.0.2.10"), far("tên", "camera-1"), empty],
    });
    for (id, state, outcome) in [
        ("xa", CameraState::Locked, Outcome::DeviceLocked),
        ("tên", CameraState::BadAddress, Outcome::BadAddress),
        ("trống", CameraState::Incomplete, Outcome::NoTarget),
    ] {
        studio.state(id, state).await;
        let ptz = &studio.ptz;
        let refused = ptz.hold(Some(id), Source::App, hold(1, 1.0, 0.0, 0.0));
        assert_eq!(refused.unwrap_err().outcome, outcome);
        let refused = ptz.command(Some(id), Source::App, PtzCommand::Home).await;
        assert_eq!(refused.unwrap_err().outcome, outcome);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_lamp_follows_the_input_and_never_expires() {
    let studio = studio().await;
    let mut setup = studio.ptz.setup();
    let camera = &mut setup.cameras[2];
    (camera.tally_input, camera.green) = (Some(input(2)), true);
    studio.ptz.set_setup(setup);
    let lamps = |s: &Studio| s.devices.camera(Wire::Tcp, |c| c.lamps(Instant::now()));
    // Input 2 đang ở Preview trong show mẫu.
    studio.wait("đèn xanh", |s| lamps(s) == (false, true)).await;
    studio.rig.sim.call("Cut", None).unwrap();
    studio.wait("đèn đỏ", |s| lamps(s) == (true, false)).await;
    studio
        .wait("bảng báo đèn", |s| {
            s.ptz.view().cameras[2].lit == Tally::Program
        })
        .await;
    // Camera tự tắt đèn sau 15 giây, nên app phải nhắc lại.
    let red = "81 01 7E 01 0A 00 02 FF";
    let asked = |s: &Studio| s.packets(Wire::Tcp).iter().filter(|p| *p == red).count();
    studio.wait("nhắc lại", |s| asked(s) >= 2).await;

    let light = |light| {
        let command = PtzCommand::Light(light);
        studio.ptz.command(Some("tcp"), Source::App, command)
    };
    light(CameraLight::Off).await.unwrap();
    studio.wait("tắt tay", |s| lamps(s) == (false, false)).await;
    light(CameraLight::On).await.unwrap();
    studio.wait("bật tay", |s| lamps(s) == (true, false)).await;
    studio.ptz.leave(LIMIT).await;
    assert_eq!(lamps(&studio), (false, false));
}

/// App đang thoát mà máy tính bảng vẫn giữ nút, hoặc vừa bấm nút mới: không gói nào được đi nữa, vì
/// sau đó không còn ai dừng camera.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_moves_or_lights_up_again_once_the_app_is_leaving() {
    let studio = studio().await;
    let ptz = &studio.ptz;
    let light = PtzCommand::Light(CameraLight::On);
    ptz.command(Some("tcp"), Source::App, light).await.unwrap();
    let press = |seq, pan| ptz.hold(Some("tcp"), Source::Tablet, hold(seq, pan, 0.0, 0.0));
    press(1, 1.0).unwrap();
    studio.wait("quay", |s| s.moving("tcp")).await;
    ptz.leave(LIMIT).await;
    let red = |s: &Studio| s.devices.camera(Wire::Tcp, |c| c.lamps(Instant::now()).0);
    assert!(!studio.moving("tcp") && !red(&studio));
    let before = studio.packets(Wire::Tcp).len();
    // Vẫn giữ, thả ra, rồi bấm lại hướng khác.
    for (seq, pan) in [(2, 1.0), (3, 0.0), (4, -1.0), (5, -1.0)] {
        press(seq, pan).unwrap();
        sleep(Duration::from_millis(60)).await;
    }
    ptz.nudge(Some("tcp"), Source::Companion, [0.0, 1.0, 0.0, 0.0])
        .unwrap();
    assert!(
        ptz.command(Some("tcp"), Source::Tablet, PtzCommand::Home)
            .await
            .is_err()
    );
    sleep(Duration::from_millis(200)).await;
    assert!(!studio.moving("tcp") && !red(&studio));
    assert_eq!(
        studio.packets(Wire::Tcp).len(),
        before,
        "{:?}",
        studio.packets(Wire::Tcp)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn remembers_cameras_and_steps_through_them() {
    let studio = studio().await;
    let ptz = &studio.ptz;
    assert_eq!(ptz.view().active.as_deref(), Some("sony"));
    ptz.step(-1);
    assert_eq!(ptz.view().active.as_deref(), Some("vmix"));
    ptz.step(1);
    ptz.step(1);
    assert_eq!(ptz.view().active.as_deref(), Some("udp"));
    ptz.command(None, Source::Midi, PtzCommand::Speed(200))
        .await
        .unwrap();
    assert_eq!(ptz.speed(None), Some(100));
    for speed in 1..=40 {
        let command = PtzCommand::Speed(speed);
        ptz.command(None, Source::Midi, command).await.unwrap();
    }
    let mut setup = ptz.setup();
    setup.cameras[1].presets = vec![CameraPreset {
        number: 1,
        name: " Bục phát biểu ".into(),
        input: None,
    }];
    ptz.set_setup(setup);
    let again = Ptz::spawn(
        &studio.rig.player,
        &studio.rig.connection,
        Some(studio.dir.path()),
        LIMIT,
    );
    assert_eq!(again.setup(), ptz.setup());
    assert_eq!(again.setup().cameras[1].speed, 40);
    assert_eq!(again.view().cameras[1].presets[0].name, "Bục phát biểu");
}
