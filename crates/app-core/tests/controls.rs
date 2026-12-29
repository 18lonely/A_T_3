//! MIDI và joystick bằng thiết bị ảo, chạy tới vMix giả lập và camera giả lập (F-26, FR-80).
//! Không ca nào mở thiết bị thật của máy.

mod common;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use app_core::{
    Action, ActionGroup, Assignment, CameraLight, CameraLink, CameraState, Control, ControlSetup,
    Controls, Device, DeviceKind, EditPlan, Outcome, Ptz, PtzCamera, PtzSetup, Signal, SignalMode,
    SignalRef, State, VIRTUAL_DEVICE, Value, ViscaWire,
};
use common::{Rig, input, rig};
use device_sim::{DeviceSim, Ports, Wire};
use domain::{AfterCue, Cue, EditError, PlanEdit};
use tokio::time::sleep;
use vmix_sim::SimOptions;

const LEFT_X: Control = Control::Axis { code: 1 };
const LEFT_Y: Control = Control::Axis { code: 2 };
const RIGHT_Y: Control = Control::Axis { code: 5 };
const KNOB: Control = Control::Cc {
    channel: 1,
    number: 20,
};
const fn button(code: u32) -> Control {
    Control::Button { code }
}
const fn note(number: u8) -> Control {
    Control::Note { channel: 1, number }
}

struct Desk {
    rig: Rig,
    devices: DeviceSim,
    ptz: Ptz,
    controls: Controls,
    dir: tempfile::TempDir,
}

fn from(control: Control) -> SignalRef {
    let kind = match control {
        Control::Axis { .. } | Control::Button { .. } => DeviceKind::Joystick,
        _ => DeviceKind::Midi,
    };
    SignalRef {
        device: Device {
            kind,
            name: VIRTUAL_DEVICE.into(),
        },
        control,
    }
}

fn assign(control: Control, group: ActionGroup, name: &str) -> Assignment {
    Assignment {
        id: String::new(),
        enabled: true,
        signal: Some(from(control)),
        action: Action::new(group, name),
        mode: SignalMode::Absolute,
        sensitivity: 1.0,
        invert: false,
    }
}

async fn desk(assignments: Vec<Assignment>) -> Desk {
    let dir = tempfile::tempdir().unwrap();
    let options = SimOptions {
        version: "30.0.0.12".into(),
        ..Default::default()
    };
    let rig = rig(options, Some(&dir.path().join("logs"))).await;
    let devices = DeviceSim::start(Ports::default()).unwrap();
    let limit = Duration::from_millis(600);
    let ptz = Ptz::spawn(&rig.player, &rig.connection, None, limit);
    let visca = |id: &str, wire, port| PtzCamera {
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
        light: CameraLight::Off,
        tally_input: None,
        green: false,
        track: Default::default(),
    };
    ptz.set_setup(PtzSetup {
        cameras: vec![
            visca("một", ViscaWire::Tcp, devices.ports.tcp),
            visca("hai", ViscaWire::Udp, devices.ports.udp),
        ],
    });
    let ready = Instant::now();
    while !ptz
        .view()
        .cameras
        .iter()
        .all(|c| c.state == CameraState::Ready)
    {
        assert!(ready.elapsed().as_secs() < 5);
        sleep(Duration::from_millis(5)).await;
    }
    rig.open(|plan| {
        for number in 1..=3 {
            plan.cues.push(Arc::new(Cue {
                id: format!("c{number}"),
                name: format!("Cue {number}"),
                length: 60,
                ..Default::default()
            }));
        }
    });
    let editor = rig.player.clone();
    let edit: EditPlan = Arc::new(move |edit: PlanEdit| {
        let plan = editor.plan().ok_or(EditError::CueNotFound)?;
        editor.set_plan(Some(Arc::new(plan.apply(edit)?)));
        Ok(())
    });
    // `false`: bộ đọc thiết bị thật bị khóa, dù ca thử có bật công tắc.
    let controls = Controls::spawn(&rig.player, &ptz, edit, Some(dir.path()), false);
    let desk = Desk {
        rig,
        devices,
        ptz,
        controls,
        dir,
    };
    desk.set(assignments).await;
    desk
}

impl Desk {
    async fn set(&self, assignments: Vec<Assignment>) {
        let count = assignments.len();
        self.controls.set_setup(ControlSetup {
            midi: true,
            joystick: true,
            assignments,
        });
        self.wait("nhận phép gán", |d| {
            d.controls.view().setup.assignments.len() == count
        })
        .await;
    }

    fn send(&self, control: Control, value: Value) {
        self.controls.virtual_signal(Signal {
            from: from(control),
            value,
        });
    }

    fn press(&self, control: Control) {
        self.send(control, Value::Press);
        self.send(control, Value::Release);
    }

    async fn wait(&self, what: &str, check: impl Fn(&Self) -> bool) {
        let started = Instant::now();
        while !check(self) {
            assert!(started.elapsed().as_secs() < 5, "không thấy: {what}");
            sleep(Duration::from_millis(3)).await;
        }
    }

    fn camera<T>(&self, wire: Wire, look: impl FnOnce(&mut device_sim::Camera) -> T) -> T {
        self.devices.camera(wire, look)
    }

    fn state(&self) -> (State, Option<String>) {
        let view = self.rig.player.view();
        (view.state, view.cue)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn one_stick_drives_pan_and_tilt_and_letting_go_stops() {
    let zoom = Assignment {
        action: Action {
            camera: Some("hai".into()),
            ..Action::new(ActionGroup::Ptz, "zoom")
        },
        ..assign(RIGHT_Y, ActionGroup::Ptz, "zoom")
    };
    let desk = desk(vec![
        assign(LEFT_X, ActionGroup::Ptz, "pan"),
        assign(LEFT_Y, ActionGroup::Ptz, "tilt"),
        zoom,
    ])
    .await;
    desk.send(LEFT_X, Value::Axis(1.0));
    desk.send(LEFT_Y, Value::Axis(-1.0));
    // Cần phải lái camera khác, cùng lúc.
    desk.send(RIGHT_Y, Value::Axis(1.0));
    desk.wait("hai camera cùng chạy", |d| {
        d.camera(Wire::Tcp, |c| (c.pan, c.tilt)) == (24, -20)
            && d.camera(Wire::Udp, |c| c.zoom) == 8
    })
    .await;
    // Cần đứng yên ở chỗ lệch thì Windows không gửi gì, nhưng camera vẫn phải chạy tiếp.
    for _ in 0..8 {
        sleep(Duration::from_millis(100)).await;
        desk.send(RIGHT_Y, Value::Axis(1.0));
        assert!(desk.camera(Wire::Tcp, |c| c.moving()));
    }
    desk.send(LEFT_X, Value::Axis(0.0));
    desk.send(LEFT_Y, Value::Axis(0.02));
    let let_go = Instant::now();
    desk.wait("camera một dừng", |d| {
        !d.camera(Wire::Tcp, |c| c.moving())
    })
    .await;
    assert!(let_go.elapsed() < Duration::from_millis(100));
    assert!(
        desk.camera(Wire::Udp, |c| c.moving()),
        "camera hai còn chạy"
    );
    // Thiết bị im bặt: dừng trong 500 ms (BR-36).
    desk.send(RIGHT_Y, Value::Axis(0.9));
    let lost = Instant::now();
    desk.wait("camera hai dừng", |d| {
        !d.camera(Wire::Udp, |c| c.moving())
    })
    .await;
    println!("dừng sau {:?}", lost.elapsed());
    assert!(
        lost.elapsed() < Duration::from_millis(500),
        "{:?}",
        lost.elapsed()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn plan_and_camera_buttons() {
    let mut cue = assign(note(40), ActionGroup::Plan, "cue");
    cue.action.number = Some(3);
    let mut preset = assign(note(41), ActionGroup::Ptz, "preset");
    preset.action.number = Some(4);
    let desk = desk(vec![
        assign(note(36), ActionGroup::Plan, "go"),
        assign(note(37), ActionGroup::Plan, "next"),
        assign(note(38), ActionGroup::Plan, "toggle"),
        assign(note(39), ActionGroup::Plan, "waittoggle"),
        cue,
        preset,
        assign(button(1), ActionGroup::Ptz, "camnext"),
        assign(button(2), ActionGroup::Ptz, "zoomin"),
        assign(note(42), ActionGroup::Plan, "stop"),
    ])
    .await;
    let at = |cue: &str| (State::Running, Some(cue.to_owned()));
    desk.press(note(36));
    desk.wait("GO", |d| d.state() == at("c1")).await;
    desk.press(note(37));
    desk.wait("cue kế", |d| d.state() == at("c2")).await;
    desk.press(note(40));
    desk.wait("cue 3", |d| d.state() == at("c3")).await;
    desk.press(note(38));
    desk.wait("tạm dừng", |d| d.state().0 == State::Paused)
        .await;
    desk.press(note(39));
    let waits = |d: &Desk| d.rig.player.plan().unwrap().cues[2].after == AfterCue::WaitGo;
    desk.wait("Chờ GO", waits).await;
    // Không còn cue nào phía sau: báo lỗi, chương trình không đổi.
    desk.press(note(37));
    desk.wait("báo lỗi", |d| {
        let view = d.controls.view();
        view.problem
            .as_ref()
            .is_some_and(|p| p.problem.outcome == Outcome::NoCue)
    })
    .await;
    desk.press(note(42));
    desk.wait("dừng", |d| d.state().0 == State::Idle).await;

    desk.press(button(1));
    desk.press(note(41));
    desk.wait("preset ở camera hai", |d| {
        d.camera(Wire::Udp, |c| c.place == "preset 3")
    })
    .await;
    desk.send(button(2), Value::Press);
    desk.wait("zoom", |d| d.camera(Wire::Udp, |c| c.zoom == 8))
        .await;
    desk.send(button(2), Value::Release);
    desk.wait("thôi zoom", |d| d.camera(Wire::Udp, |c| c.zoom == 0))
        .await;

    // FR-80: nhật ký nói đúng ai đã bấm.
    desk.rig.player.close();
    let logs = std::fs::read_dir(desk.dir.path().join("logs")).unwrap();
    let text: String = logs
        .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
        .collect();
    let has = |event: &str, source: &str| {
        let mut lines = text.lines();
        lines.any(|l| l.contains(event) && l.contains(&format!("\"source\":\"{source}\"")))
    };
    assert!(has("\"go\"", "midi") && has("PTZPreset", "midi"), "{text}");
    assert!(has("PTZMove", "joystick"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn every_vmix_audio_and_replay_action_reaches_vmix() {
    let desk = desk(Vec::new()).await;
    let mut list = Vec::new();
    let mut wanted = Vec::new();
    let mut add = |group, name: &str, change: &dyn Fn(&mut Action), sent: &'static str| {
        let mut assignment = assign(note(list.len() as u8), group, name);
        change(&mut assignment.action);
        list.push(assignment);
        wanted.push(sent);
    };
    use ActionGroup::{Audio, Replay, Vmix};
    let plain = |_: &mut Action| {};
    let number = |n| move |a: &mut Action| a.number = Some(n);
    let on = |n| move |a: &mut Action| a.input = Some(input(n));
    let fade = |a: &mut Action| {
        a.input = Some(input(3));
        a.effect = Some("Fade".into());
    };
    let bus = |a: &mut Action| a.bus = Some('A');
    add(Vmix, "totrans", &fade, "Fade&Input=#03");
    add(Vmix, "preview", &on(2), "PreviewInput&Input=#02");
    add(Vmix, "cut", &plain, "Cut");
    add(Vmix, "cutdirect", &on(1), "CutDirect&Input=#01");
    add(Vmix, "fade", &plain, "Fade");
    add(Vmix, "transition", &number(2), "Transition2");
    add(Vmix, "stinger", &number(3), "Stinger3");
    add(Vmix, "quickplay", &on(6), "QuickPlay&Input=#06");
    add(Vmix, "overlayoff", &number(1), "OverlayInput1Out");
    add(Vmix, "overlayalloff", &plain, "OverlayInputAllOff");
    add(Vmix, "ftb", &plain, "FadeToBlack");
    add(Vmix, "rec", &plain, "StartRecording");
    add(Vmix, "stream", &plain, "StartStreaming");
    add(Vmix, "external", &plain, "StartExternal");
    add(Vmix, "multicorder", &plain, "StartMultiCorder");
    add(
        Audio,
        "mastermute",
        &plain,
        "SetMasterVolumeFade&Value=0,300",
    );
    add(Audio, "busmute", &bus, "SetBusAVolumeFade&Value=0,300");
    add(
        Audio,
        "inputmute",
        &on(6),
        "SetVolumeFade&Input=#06&Value=0,300",
    );
    add(Replay, "rec", &plain, "ReplayStartRecording");
    add(Replay, "camera", &number(4), "ReplayCamera4");
    add(Replay, "speedset", &number(50), "ReplaySetSpeed&Value=0.5");
    add(Replay, "speedup", &plain, "ReplaySetSpeed&Value=0.55");
    add(Replay, "speeddown", &plain, "ReplaySetSpeed&Value=0.5");
    add(Replay, "markin", &plain, "ReplayMarkIn");
    add(Replay, "markout", &plain, "ReplayMarkOut");
    add(Replay, "markinout", &number(10), "ReplayMarkInOut&Value=10");
    add(Replay, "markcancel", &plain, "ReplayMarkCancel");
    add(Replay, "chana", &plain, "ReplaySelectChannelA");
    add(Replay, "chanb", &plain, "ReplaySelectChannelB");
    add(Replay, "chanab", &plain, "ReplaySelectChannelAB");
    add(Replay, "swap", &plain, "ReplaySwapChannels");
    add(Replay, "golive", &plain, "ReplayLive");
    add(Replay, "now", &plain, "ReplayJumpToNow");
    add(Replay, "play", &plain, "ReplayPlay");
    add(Replay, "pause", &plain, "ReplayPause");
    add(Replay, "forward", &plain, "ReplayPlayForward");
    add(Replay, "backward", &plain, "ReplayPlayBackward");
    add(Replay, "ff", &plain, "ReplayFastForward&Value=5");
    add(Replay, "rew", &plain, "ReplayFastBackward&Value=5");
    add(Replay, "framefwd", &plain, "ReplayJumpFrames&Value=1");
    add(Replay, "frameback", &plain, "ReplayJumpFrames&Value=-1");
    add(Replay, "next", &plain, "ReplaySelectNextEvent");
    add(Replay, "prev", &plain, "ReplaySelectPreviousEvent");
    add(Replay, "playsel", &plain, "ReplayPlaySelectedEvent");
    add(
        Replay,
        "playselout",
        &plain,
        "ReplayPlaySelectedEventToOutput",
    );
    add(Replay, "playlastout", &plain, "ReplayPlayLastEventToOutput");
    add(Replay, "updspeed", &plain, "ReplayUpdateSelectedSpeed");
    add(Replay, "quad", &plain, "ReplayToggleQuadMode");
    add(Replay, "stop", &plain, "ReplayStopEvents");
    desk.set(list).await;
    for (index, command) in wanted.iter().enumerate() {
        desk.press(note(index as u8));
        desk.wait(command, |d| d.rig.sent().len() > index).await;
        assert_eq!(desk.rig.sent()[index], *command);
    }
    let problem = desk.controls.view().problem.clone();
    assert_eq!(problem, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn knobs_set_levels_and_the_last_value_always_arrives() {
    let speed = assign(KNOB, ActionGroup::Ptz, "speed");
    let master = Assignment {
        signal: Some(from(Control::Pitch { channel: 1 })),
        ..assign(KNOB, ActionGroup::Audio, "master")
    };
    let turn = Control::Cc {
        channel: 1,
        number: 21,
    };
    let relative = Assignment {
        mode: SignalMode::Twos,
        sensitivity: 2.0,
        ..assign(turn, ActionGroup::Audio, "master")
    };
    let desk = desk(vec![speed, master, relative]).await;
    let pitch = Control::Pitch { channel: 1 };
    for step in 0..=80 {
        desk.send(pitch, Value::Level(step as f32 / 100.0));
        desk.send(KNOB, Value::Level(step as f32 / 100.0));
    }
    desk.wait("Master 80", |d| {
        d.rig
            .sent()
            .last()
            .is_some_and(|c| c == "SetMasterVolume&Value=80")
    })
    .await;
    assert!(desk.rig.sent().len() < 6, "{:?}", desk.rig.sent());
    desk.wait("tốc độ 80", |d| d.ptz.speed(None) == Some(80))
        .await;
    // Núm xoay vô tận: ba nấc lùi, độ nhạy 2.
    for _ in 0..3 {
        desk.send(turn, Value::Level(127.0 / 127.0));
    }
    desk.wait("Master 74", |d| {
        d.rig
            .sent()
            .last()
            .is_some_and(|c| c == "SetMasterVolume&Value=74")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn learning_conflicts_and_files() {
    let desk = desk(vec![assign(note(1), ActionGroup::Plan, "go")]).await;
    desk.controls.learn(true);
    desk.wait("đang chờ", |d| d.controls.view().learning).await;
    desk.press(note(1));
    desk.wait("đã học", |d| d.controls.view().learned.is_some())
        .await;
    let view = desk.controls.view();
    assert_eq!(view.learned, Some(from(note(1))));
    assert!(!view.learning);
    assert_eq!(desk.state().0, State::Idle, "đang học thì không chạy lệnh");

    let same = vec![
        assign(note(1), ActionGroup::Plan, "go"),
        assign(note(1), ActionGroup::Plan, "stop"),
    ];
    desk.set(same).await;
    assert_eq!(desk.controls.view().conflicts.len(), 2);
    let file = desk.controls.export();
    desk.set(Vec::new()).await;
    assert_eq!(desk.controls.import(&file), Ok(2));
    desk.wait("đã nhập", |d| {
        d.controls.view().setup.assignments.len() == 2
    })
    .await;
    assert!(desk.controls.import(b"?").is_err());
    let saved = std::fs::read_to_string(desk.dir.path().join("midi.json")).unwrap();
    assert!(saved.contains("\"stop\""));
}

/// Lưu preset của camera qua vMix từ bàn MIDI không được tự tạo input mới.
#[tokio::test(flavor = "multi_thread")]
async fn a_midi_store_never_creates_an_input() {
    let desk = desk(vec![assign(note(1), ActionGroup::Ptz, "store")]).await;
    let mut setup = desk.ptz.setup();
    setup.cameras.truncate(1);
    setup.cameras[0].link = CameraLink::Vmix {
        input: Some(input(2)),
    };
    desk.ptz.set_setup(setup);
    desk.wait("camera qua vMix", |d| d.ptz.view().cameras[0].vmix)
        .await;
    desk.press(note(1));
    desk.wait("báo lỗi", |d| {
        let problem = d.controls.view().problem.clone();
        problem.is_some_and(|p| p.problem.outcome == Outcome::WillCreateInput)
    })
    .await;
    assert!(desk.rig.sent().is_empty());
}

/// Nút MIDI đảo trạng thái tự bám ở lõi, nên bấm dồn dập vẫn tính đủ số lần.
#[tokio::test(flavor = "multi_thread")]
async fn a_midi_button_toggles_face_tracking() {
    let desk = desk(vec![assign(note(40), ActionGroup::Ptz, "track")]).await;
    let press = || desk.press(note(40));
    press();
    desk.wait("báo chưa có địa chỉ hình", |d| {
        let view = d.controls.view();
        view.problem
            .as_ref()
            .is_some_and(|p| p.problem.outcome == app_core::Outcome::NoPicture)
    })
    .await;
    let mut setup = desk.ptz.setup();
    setup.cameras[0].track.picture = desk.devices.picture_url(Wire::Tcp);
    desk.ptz.set_setup(setup);
    let on = |d: &Desk| d.ptz.view().cameras[0].track.on;
    press();
    desk.wait("bật", on).await;
    press();
    press();
    press();
    desk.wait("tắt", |d| !on(d)).await;
    sleep(Duration::from_millis(100)).await;
    assert!(!on(&desk));
}
