//! Tự động bám khuôn mặt với camera ảo khép kín (F-24, BR-36, BR-37, FR-52, R6): camera quay thì
//! khuôn mặt trong hình dịch theo. Mọi thứ chạy trên loopback.

mod common;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use app_core::{
    CameraLight, CameraLink, CameraState, MockInfo, Outcome, Ptz, PtzCamera, PtzCommand, PtzMove,
    PtzSetup, Source, TrackEdit, TrackLost, TrackOnAir, TrackProblem, TrackSetup, TrackState,
    TrackView, ViscaWire, Vision,
};
use common::{Rig, input, key, rig};
use device_sim::{DeviceSim, Feed, Head, Jerk, Person, Ports, Walk, Wire, jerk};
use tokio::time::sleep;
use tracking::{Detector, Face, Frame, YuNet};
use vmix_sim::SimOptions;

/// BR-36.
const LIMIT: Duration = Duration::from_millis(500);

/// Bộ nhận diện của app, và treo hoặc hỏng khi được bảo.
#[derive(Clone, Default)]
struct Trouble {
    hang: Arc<AtomicBool>,
    crash: Arc<AtomicBool>,
    frames: Arc<AtomicU32>,
}

struct Watched(Trouble, YuNet);

impl Detector for Watched {
    fn detect(&mut self, frame: &Frame) -> Vec<Face> {
        self.0.frames.fetch_add(1, Ordering::Relaxed);
        while self.0.hang.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!self.0.crash.load(Ordering::Relaxed), "hỏng có chủ ý");
        self.1.detect(frame)
    }
}

/// `fake-ffmpeg` nằm cạnh các chương trình khác của `target`.
fn fake_ffmpeg() -> Option<std::path::PathBuf> {
    let own = std::env::current_exe().unwrap();
    let mut folders = own.ancestors().skip(1);
    folders.find_map(|folder| {
        let path = folder.join("fake-ffmpeg.exe");
        path.exists().then_some(path)
    })
}

struct Studio {
    rig: Rig,
    devices: DeviceSim,
    ptz: Ptz,
    trouble: Trouble,
    dir: tempfile::TempDir,
}

/// Bốn camera: ba kiểu VISCA và một qua vMix. Input 1 là của ba camera VISCA, đang không lên sóng.
async fn studio() -> Studio {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("logs");
    let rig = rig(SimOptions::default(), Some(&logs)).await;
    rig.sim.call("CutDirect", Some("4")).unwrap();
    let devices = DeviceSim::start(Ports::default()).unwrap();
    let trouble = Trouble::default();
    let own = trouble.clone();
    let vision = Vision {
        detector: Arc::new(move || Box::new(Watched(own.clone(), YuNet::built_in()))),
        ffmpeg: Arc::new(fake_ffmpeg),
    };
    let limit = Duration::from_millis(600);
    let ptz = Ptz::spawn_with(
        &rig.player,
        &rig.connection,
        Some(dir.path()),
        limit,
        vision,
    );
    let camera = |id: &str, link, picture: String| PtzCamera {
        id: id.into(),
        name: id.into(),
        link,
        speed: 100,
        presets: Vec::new(),
        light: CameraLight::Off,
        tally_input: Some(input(1)),
        green: false,
        track: TrackSetup {
            picture,
            ..TrackSetup::default()
        },
    };
    let visca = |id: &str, wire, port, from| {
        let link = CameraLink::Visca {
            wire,
            host: "127.0.0.1".into(),
            port,
            address: 1,
            first_preset: 0,
        };
        camera(id, link, devices.picture_url(from))
    };
    let link = CameraLink::Vmix {
        input: Some(input(3)),
    };
    let own = format!("http://127.0.0.1:{}/_picture/3.jpg", rig.sim.http_port);
    let cameras = vec![
        visca("sony", ViscaWire::Sony, devices.ports.sony, Wire::Sony),
        visca("udp", ViscaWire::Udp, devices.ports.udp, Wire::Udp),
        visca("tcp", ViscaWire::Tcp, devices.ports.tcp, Wire::Tcp),
        camera("vmix", link, own),
    ];
    ptz.set_setup(PtzSetup { cameras });
    let studio = Studio {
        rig,
        devices,
        ptz,
        trouble,
        dir,
    };
    studio
        .rig
        .vmix("input 4 lên sóng", |v| v.program == Some(4))
        .await;
    for id in ALL {
        studio
            .wait("sẵn sàng", |s| s.camera(id).state == CameraState::Ready)
            .await;
    }
    studio
}

const ALL: [&str; 4] = ["sony", "udp", "tcp", "vmix"];

fn wire(id: &str) -> Wire {
    match id {
        "sony" => Wire::Sony,
        "udp" => Wire::Udp,
        _ => Wire::Tcp,
    }
}

fn hold(sequence: u64, pan: f32) -> PtzMove {
    PtzMove {
        holder: "máy 1".into(),
        seq: Some(sequence),
        pan,
        ..PtzMove::default()
    }
}

impl Studio {
    async fn wait(&self, what: &str, mut check: impl FnMut(&Self) -> bool) {
        let started = Instant::now();
        while !check(self) {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "không thấy: {what}: {:?}",
                self.states()
            );
            sleep(Duration::from_millis(5)).await;
        }
    }

    fn states(&self) -> Vec<TrackView> {
        self.ptz.view().cameras.iter().map(|c| c.track).collect()
    }

    fn camera(&self, id: &str) -> app_core::CameraView {
        let view = self.ptz.view();
        view.cameras.iter().find(|c| c.id == id).unwrap().clone()
    }

    fn track(&self, id: &str) -> TrackView {
        self.camera(id).track
    }

    fn on(&self, id: &str) {
        self.ptz.track(Some(id), Some(true)).unwrap();
    }

    async fn state(&self, id: &str, wanted: TrackState) {
        self.wait(&format!("{id} {wanted:?}"), |s| s.track(id).state == wanted)
            .await;
    }

    async fn problem(&self, id: &str, wanted: TrackProblem) {
        self.wait(&format!("{id} {wanted:?}"), |s| {
            let track = s.track(id);
            track.state == TrackState::Failed && track.problem == Some(wanted)
        })
        .await;
    }

    fn people(&self, people: &[Person]) {
        self.devices.people(people);
        self.rig.sim.change(|show| show.people = people.to_vec());
    }

    fn head<T>(&self, id: &str, look: impl FnOnce(&mut Head) -> T) -> T {
        if id != "vmix" {
            return self.devices.camera(wire(id), |c| look(&mut c.head));
        }
        let mut result = None;
        self.rig.sim.change(|show| {
            result = Some(look(&mut show.ptz.entry(key(3)).or_default().head));
        });
        result.unwrap()
    }

    fn offset(&self, id: &str, person: &Person) -> f64 {
        self.head(id, |head| head.offset(person))[0]
    }

    fn moving(&self, id: &str) -> bool {
        if id != "vmix" {
            return self.devices.camera(wire(id), |c| c.moving());
        }
        let mut moving = false;
        self.rig
            .sim
            .change(|show| moving = show.ptz.get(&key(3)).is_some_and(|p| p.moving()));
        moving
    }

    fn jerk(&self, id: &str, since: Instant) -> Jerk {
        self.head(id, |head| jerk(&head.orders, since))
    }

    fn edit(&self, id: &str, change: impl FnOnce(&mut PtzCamera)) {
        let mut setup = self.ptz.setup();
        change(setup.cameras.iter_mut().find(|c| c.id == id).unwrap());
        self.ptz.set_setup(setup);
    }

    fn set_picture(&self, id: &str, url: impl Into<String>) {
        self.edit(id, |camera| camera.track.picture = url.into());
    }

    fn feed(&self, id: &str, feed: Feed) {
        self.devices.camera(wire(id), |c| c.feed = feed);
    }

    fn log(&self) -> String {
        let logs = std::fs::read_dir(self.dir.path().join("logs")).unwrap();
        let files = logs.map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap());
        files.collect()
    }

    /// Chờ camera đứng, trả về lúc nó đứng.
    async fn stopped(&self, id: &str, from: Instant) -> Duration {
        while self.moving(id) {
            assert!(from.elapsed() < Duration::from_secs(2), "{id} vẫn quay");
            sleep(Duration::from_millis(1)).await;
        }
        from.elapsed()
    }
}

/// Người đứng lệch rồi đi lại. Cả ba kiểu VISCA có rơi gói, và camera qua vMix. Đang lên sóng ở chế
/// độ nhẹ nhàng thì phải bám được mà vẫn trong giới hạn tốc độ và gia tốc.
#[tokio::test(flavor = "multi_thread")]
async fn the_loop_centres_a_face_and_keeps_it_while_it_walks() {
    let studio = studio().await;
    studio.rig.sim.call("CutDirect", Some("1")).unwrap();
    studio
        .rig
        .vmix("input 1 lên sóng", |v| v.program == Some(1))
        .await;
    for wire in [Wire::Sony, Wire::Udp] {
        studio.devices.camera(wire, |c| c.loss = 0.08);
    }
    let host = Person::new(18.0, 5.0);
    studio.people(&[host]);
    let begun = Instant::now();
    for id in ALL {
        studio.on(id);
    }
    let mut centred = [None; 4];
    while centred.iter().any(Option::is_none) {
        assert!(begun.elapsed() < Duration::from_secs(10), "{centred:?}");
        for (at, id) in centred.iter_mut().zip(ALL) {
            let [x, y] = studio.head(id, |head| head.offset(&host));
            if at.is_none() && x.abs() < 0.1 && y.abs() < 0.13 {
                *at = Some(begun.elapsed().as_millis());
            }
        }
        sleep(Duration::from_millis(10)).await;
    }
    println!("mặt vào giữa sau {centred:?} ms");
    // Người đứng yên thì camera cũng phải đứng yên.
    sleep(Duration::from_millis(2500)).await;
    let settled = Instant::now();
    sleep(Duration::from_millis(2000)).await;
    for id in ALL {
        let jerk = studio.jerk(id, settled);
        assert!(
            !studio.moving(id) && jerk.fastest == 0.0,
            "{id} còn quay: {jerk:?}"
        );
        assert_eq!(studio.track(id).state, TrackState::Following, "{id}");
    }

    // Đi qua lại, nhanh nhất khoảng 7 độ mỗi giây.
    let walker = host.walking(Walk::Pace {
        reach: 14.0,
        seconds: 12.0,
    });
    studio.people(&[walker]);
    let walking = Instant::now();
    let mut worst = [0.0f64; 4];
    while walking.elapsed() < Duration::from_secs(14) {
        for (worst, id) in worst.iter_mut().zip(ALL) {
            *worst = worst.max(studio.offset(id, &walker).abs());
        }
        sleep(Duration::from_millis(20)).await;
    }
    for (worst, id) in worst.iter().zip(ALL) {
        let all = studio.jerk(id, begun);
        let walk = studio.jerk(id, walking);
        println!("{id}: lệch nhiều nhất {worst:.2} khung, khi đi {walk:?}");
        assert!(*worst < 0.35, "{id} để mặt lệch {worst}");
        // Trần khi lên sóng là 0,3, cộng nửa nấc làm tròn.
        assert!(all.fastest <= 0.33, "{id}: {all:?}");
        assert!(walk.hardest <= 1.4, "{id}: {walk:?}");
        // Người đổi chiều hai lần, camera không đổi chiều nhiều hơn mấy.
        assert!(walk.turns <= 5, "{id}: {walk:?}");
        assert_eq!(studio.track(id).state, TrackState::Following, "{id}");
    }
    let lost = [Wire::Sony, Wire::Udp].map(|w| studio.devices.camera(w, |c| c.lost));
    println!("gói đã rơi: {lost:?}");
    assert!(lost.iter().all(|lost| *lost > 0));
    for id in ALL {
        studio.ptz.track(Some(id), Some(false)).unwrap();
    }
    for id in ALL {
        studio.wait("dừng", |s| !s.moving(id)).await;
    }
    studio
        .wait("nhật ký", |s| s.log().matches("\"track\"").count() >= 4)
        .await;
    let log = studio.log();
    assert!(
        !log.contains("offset") && !log.contains("_picture"),
        "{log}"
    );
}

/// Hình đứng, bộ nhận diện treo, nguồn hình im: camera dừng dưới 500 ms, đo trên từng kiểu nối.
#[tokio::test(flavor = "multi_thread")]
async fn a_stalled_picture_or_detector_stops_the_camera_in_time() {
    let studio = studio().await;
    let mut took = Vec::new();
    for (round, what) in [
        "hình đứng",
        "nguồn hình im",
        "bộ nhận diện treo",
        "hình đứng qua bộ nén",
    ]
    .iter()
    .enumerate()
    {
        for id in ["sony", "udp", "tcp"] {
            studio.head(id, |head| head.place(0.0, 0.0));
            let runner = Person::new(20.0, 0.0).walking(Walk::Go {
                to: 400.0,
                speed: 9.0,
            });
            studio.people(&[runner]);
            studio.on(id);
            studio.state(id, TrackState::Following).await;
            studio.wait("đang quay", |s| s.moving(id)).await;
            sleep(Duration::from_millis(700)).await;
            assert!(studio.moving(id), "{id} phải đang quay");
            let begun = Instant::now();
            match round {
                0 => studio.feed(id, Feed::Frozen),
                1 => studio.feed(id, Feed::Hang),
                3 => studio.feed(id, Feed::Shimmer),
                _ => studio.trouble.hang.store(true, Ordering::Relaxed),
            }
            let after = studio.stopped(id, begun).await;
            took.push((*what, id, after.as_millis()));
            assert!(after < LIMIT, "{id} {what}: {after:?}");
            // Không tự quay lại khi chưa có hình mới.
            sleep(Duration::from_millis(500)).await;
            assert!(!studio.moving(id));
            if round == 2 {
                studio.problem(id, TrackProblem::DetectorHung).await;
            }
            studio.trouble.hang.store(false, Ordering::Relaxed);
            studio.feed(id, Feed::Live);
            studio.ptz.track(Some(id), Some(false)).unwrap();
        }
    }
    println!("dừng sau (ms): {took:?}");
}

/// Hình đứng giả lập qua camera vMix: khung cuối quá hạn thì dừng, dù không có gì báo.
#[tokio::test(flavor = "multi_thread")]
async fn a_vmix_camera_stops_too_when_its_detector_hangs() {
    let studio = studio().await;
    studio.people(&[Person::new(20.0, 0.0).walking(Walk::Go {
        to: 400.0,
        speed: 9.0,
    })]);
    studio.on("vmix");
    studio.wait("đang quay", |s| s.moving("vmix")).await;
    sleep(Duration::from_millis(600)).await;
    let begun = Instant::now();
    studio.trouble.hang.store(true, Ordering::Relaxed);
    let after = studio.stopped("vmix", begun).await;
    println!("vmix dừng sau {after:?}");
    assert!(after < LIMIT, "{after:?}");
    studio.trouble.hang.store(false, Ordering::Relaxed);
    studio.state("vmix", TrackState::Following).await;
}

/// BR-37: tay người giành camera ngay, tự bám nghỉ 4 giây từ lần chạm cuối rồi bám lại.
#[tokio::test(flavor = "multi_thread")]
async fn a_hand_takes_the_camera_at_once_and_tracking_waits() {
    let studio = studio().await;
    for id in ALL {
        studio.people(&[Person::new(20.0, 0.0).walking(Walk::Go {
            to: 400.0,
            speed: 6.0,
        })]);
        studio.head(id, |head| head.place(0.0, 0.0));
        studio.on(id);
        studio.wait("đang quay phải", |s| s.moving(id)).await;
        sleep(Duration::from_millis(400)).await;
        // Người kéo ngược lại.
        let pressed = Instant::now();
        let left = |s: &Studio| s.head(id, |head| head.orders.last().unwrap().1[0] < -0.9);
        for beat in 1..=6u64 {
            studio
                .ptz
                .hold(Some(id), Source::Tablet, hold(beat, -1.0))
                .unwrap();
            if beat == 1 {
                studio.wait("theo tay", left).await;
                assert!(
                    pressed.elapsed() < Duration::from_millis(100),
                    "{id}: {:?}",
                    pressed.elapsed()
                );
            }
            assert!(left(&studio), "{id}: tự bám giành lại camera ở nhịp {beat}");
            sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(studio.track(id).state, TrackState::Hand, "{id}");
        studio
            .ptz
            .hold(Some(id), Source::Tablet, hold(7, 0.0))
            .unwrap();
        let released = Instant::now();
        studio.wait("dừng", |s| !s.moving(id)).await;
        while released.elapsed() < Duration::from_millis(3600) {
            assert!(
                !studio.moving(id),
                "{id} quay lại sau {:?}",
                released.elapsed()
            );
            sleep(Duration::from_millis(10)).await;
        }
        studio
            .wait("bám lại", |s| s.track(id).state != TrackState::Hand)
            .await;
        let back = released.elapsed();
        assert!((3600..4500).contains(&back.as_millis()), "{id}: {back:?}");
        studio.ptz.track(Some(id), Some(false)).unwrap();
    }
    studio
        .wait("nhật ký", |s| {
            s.log().contains("\"tablet\"") && s.log().contains("\"track\"")
        })
        .await;
}

/// Bấm Home khi tự bám đang quay, đúng lúc gói dừng bị rơi: lệnh dừng gửi lại không được chặn Home
/// giữa đường.
#[tokio::test(flavor = "multi_thread")]
async fn home_is_not_cut_short_by_a_repeated_stop() {
    let studio = studio().await;
    let host = Person::new(20.0, 0.0).walking(Walk::Go {
        to: 400.0,
        speed: 6.0,
    });
    for id in ["sony", "udp", "tcp"] {
        for lose in 0..3 {
            studio.people(&[host.walking(host.walk)]);
            studio.head(id, |head| head.place(0.0, 0.0));
            // Bật lại ngay sau khi vừa điều khiển tay: chạy luôn, không đợi hết bốn giây.
            studio.ptz.track(Some(id), Some(false)).unwrap();
            studio.on(id);
            studio.wait("đang quay", |s| s.moving(id)).await;
            studio.head(id, |head| head.place(60.0, 10.0));
            studio.devices.camera(wire(id), |c| c.lose = lose);
            let done = studio
                .ptz
                .command(Some(id), Source::App, PtzCommand::Home)
                .await;
            // Gói trần không đánh số: mất gói thì app có thể không chắc trả lời là của lệnh nào, và nói
            // thật như vậy. Nhưng camera thì phải về tới nơi.
            if let Err(problem) = done {
                assert!(lose > 0 && id != "sony", "{id} rơi {lose}: {problem:?}");
                assert_eq!(problem.outcome, Outcome::DeviceSilent);
            }
            studio
                .wait("về tới Home", |s| {
                    let [pan, tilt] = s.head(id, |head| head.aim());
                    pan.abs() < 0.01 && tilt.abs() < 0.01
                })
                .await;
            assert_eq!(studio.track(id).state, TrackState::Hand);
        }
    }
}

/// Nút Dừng tắt hẳn tự bám, không chỉ nghỉ bốn giây.
#[tokio::test(flavor = "multi_thread")]
async fn the_stop_button_turns_tracking_off() {
    let studio = studio().await;
    studio.people(&[Person::new(20.0, 0.0)]);
    studio.on("tcp");
    studio.wait("đang quay", |s| s.moving("tcp")).await;
    let begun = Instant::now();
    studio
        .ptz
        .command(Some("tcp"), Source::Tablet, PtzCommand::Stop)
        .await
        .unwrap();
    assert!(studio.stopped("tcp", begun).await < Duration::from_millis(200));
    assert!(!studio.track("tcp").on);
    sleep(Duration::from_millis(500)).await;
    assert!(!studio.moving("tcp"));
}

/// Tắt tự bám đúng lúc lệnh tự về Home còn xếp hàng, hoặc còn trên đường tới hàng: camera không được đi.
#[tokio::test(flavor = "multi_thread")]
async fn turning_off_also_cancels_the_way_home() {
    let studio = studio().await;
    let go = |id: &'static str| {
        let ptz = studio.ptz.clone();
        tokio::spawn(async move { ptz.command(Some(id), Source::Track, PtzCommand::Home).await })
    };
    for id in ["sony", "tcp"] {
        studio.head(id, |head| head.place(20.0, 5.0));
        studio.on(id);
        // Camera bỏ qua lệnh lấy nét, nên lệnh kế tiếp phải chờ.
        studio.devices.camera(wire(id), |c| c.lose = 1);
        let focus = studio.ptz.clone();
        let focus = tokio::spawn(async move {
            let command = PtzCommand::FocusAuto;
            focus.command(Some(id), Source::App, command).await
        });
        sleep(Duration::from_millis(50)).await;
        let queued = go(id);
        sleep(Duration::from_millis(50)).await;
        assert!(!queued.is_finished(), "{id}: phải còn đang xếp hàng");
        studio.ptz.track(Some(id), Some(false)).unwrap();
        let late = go(id);
        for order in [queued, late] {
            let problem = order.await.unwrap().expect_err(id);
            assert_eq!(problem.outcome, Outcome::Late, "{id}");
        }
        let _ = focus.await;
        sleep(Duration::from_millis(300)).await;
        assert_eq!(studio.head(id, |head| head.aim()), [20.0, 5.0], "{id}");
    }
}

/// FR-52: mất mặt thì về Home, về preset hoặc đứng nguyên. Đang lên sóng ở chế độ nhẹ nhàng thì không
/// tự về.
#[tokio::test(flavor = "multi_thread")]
async fn a_lost_face_goes_where_it_was_told_and_never_on_air() {
    let studio = studio().await;
    let store = PtzCommand::Store {
        number: 2,
        create: false,
    };
    studio.head("udp", |head| head.place(-12.0, 4.0));
    studio
        .ptz
        .command(Some("udp"), Source::App, store)
        .await
        .unwrap();
    let edit = |lost| TrackEdit {
        lost: Some(lost),
        lost_preset: Some(2),
        ..TrackEdit::default()
    };
    for (id, lost) in [("udp", TrackLost::Preset), ("tcp", TrackLost::Stay)] {
        studio
            .ptz
            .command(Some(id), Source::App, PtzCommand::TrackEdit(edit(lost)))
            .await
            .unwrap();
    }
    studio.people(&[Person::new(15.0, 0.0)]);
    for id in ALL {
        studio.head(id, |head| head.place(8.0, 0.0));
        studio.on(id);
        studio.state(id, TrackState::Following).await;
    }
    sleep(Duration::from_millis(1500)).await;
    let stay = studio.head("tcp", |head| head.aim());
    // Camera sony lên sóng: phải đứng nguyên dù mất mặt.
    studio.edit("sony", |c| c.tally_input = Some(input(4)));
    studio.people(&[]);
    let gone = Instant::now();
    studio.state("udp", TrackState::Returning).await;
    let waited = gone.elapsed();
    assert!((2400..4500).contains(&waited.as_millis()), "{waited:?}");
    let near = |s: &Studio, id: &str, pan: f64, tilt: f64| {
        let [x, y] = s.head(id, |head| head.aim());
        (x - pan).abs() < 0.05 && (y - tilt).abs() < 0.05
    };
    studio
        .wait("về preset 2", |s| near(s, "udp", -12.0, 4.0))
        .await;
    studio
        .wait("camera vMix về Home", |s| near(s, "vmix", 0.0, 0.0))
        .await;
    studio.state("udp", TrackState::Searching).await;
    assert!(near(&studio, "tcp", stay[0], stay[1]), "đứng nguyên");
    let [pan, _] = studio.head("sony", |head| head.aim());
    assert!(pan > 5.0, "đang lên sóng mà tự về Home: {pan}");
    assert_eq!(studio.track("sony").state, TrackState::Lost);
    // Rời sóng rồi mới về.
    studio.edit("sony", |c| c.tally_input = Some(input(1)));
    studio
        .wait("rời sóng thì về Home", |s| near(s, "sony", 0.0, 0.0))
        .await;
    let log = studio.log();
    let mut homes = log
        .lines()
        .filter(|l| l.contains("PTZHome") || l.contains("PTZPreset"));
    assert!(homes.all(|l| l.contains("\"track\"")), "{log}");
}

/// Đứng yên khi lên sóng, và không biết có lên sóng hay không thì cũng coi như đang lên sóng.
#[tokio::test(flavor = "multi_thread")]
async fn standing_still_on_air() {
    let studio = studio().await;
    let edit = TrackEdit {
        on_air: Some(TrackOnAir::Still),
        ..TrackEdit::default()
    };
    studio
        .ptz
        .command(Some("tcp"), Source::App, PtzCommand::TrackEdit(edit))
        .await
        .unwrap();
    studio.people(&[Person::new(15.0, 0.0).walking(Walk::Go {
        to: 400.0,
        speed: 5.0,
    })]);
    studio.on("tcp");
    studio.wait("đang quay", |s| s.moving("tcp")).await;
    studio.rig.sim.call("CutDirect", Some("1")).unwrap();
    studio.state("tcp", TrackState::Still).await;
    studio.wait("đứng", |s| !s.moving("tcp")).await;
    let still = Instant::now();
    sleep(Duration::from_millis(1200)).await;
    assert_eq!(studio.jerk("tcp", still).fastest, 0.0);
    studio.rig.sim.call("CutDirect", Some("4")).unwrap();
    studio.wait("bám tiếp", |s| s.moving("tcp")).await;
    assert!(!studio.track("tcp").unsure);
    studio.edit("tcp", |c| c.tally_input = None);
    studio.state("tcp", TrackState::Still).await;
    assert!(studio.track("tcp").unsure);
}

/// Hai người: bám một người từ đầu tới cuối dù người kia to hơn và đi ngang qua.
#[tokio::test(flavor = "multi_thread")]
async fn two_faces_do_not_make_the_camera_jump() {
    let studio = studio().await;
    let host = Person::new(-10.0, 0.0);
    let mut guest = Person::new(17.0, 0.0);
    guest.size = 8.0;
    studio.people(&[host, guest]);
    studio.on("tcp");
    studio
        .wait("bám người thứ nhất", |s| {
            s.offset("tcp", &host).abs() < 0.1
        })
        .await;
    guest = guest.walking(Walk::Pace {
        reach: 9.0,
        seconds: 4.0,
    });
    guest.size = 11.0;
    studio.people(&[host, guest]);
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(6) {
        assert!(
            studio.offset("tcp", &host).abs() < 0.16,
            "camera bỏ người đầu tiên"
        );
        sleep(Duration::from_millis(20)).await;
    }
    // Người thứ nhất đi khỏi: chuyển sang người kia, không về Home.
    let guest = Person::new(17.0, 0.0);
    studio.people(&[guest]);
    studio
        .wait("chuyển sang người thứ hai", |s| {
            s.offset("tcp", &guest).abs() < 0.1
        })
        .await;
    assert!(!studio.log().contains("PTZHome"));
}

/// Không có hình thì nói lý do, có hình lại thì tự chạy tiếp. Mật khẩu không lộ ở đâu.
#[tokio::test(flavor = "multi_thread")]
async fn says_why_there_is_no_picture() {
    let studio = studio().await;
    studio.people(&[Person::new(10.0, 0.0)]);
    let web = studio.devices.ports.web;
    let good = studio.devices.picture_url(Wire::Tcp);
    let secret = "s3cr3t-Mat/Khau";
    let encoded = "s3cr3t-Mat%2FKhau";
    // Cổng vừa đóng, nên không có ai nghe.
    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    studio.on("tcp");
    for (url, problem) in [
        (
            format!("http://quay:{encoded}@127.0.0.1:{closed}/a.jpg"),
            TrackProblem::Offline,
        ),
        (
            format!("http://quay:{encoded}@192.0.2.9/a.jpg"),
            TrackProblem::Locked,
        ),
        ("http://camera-1/a.jpg".into(), TrackProblem::BadAddress),
        ("https://127.0.0.1/a.jpg".into(), TrackProblem::BadUrl),
        ("-f lavfi -i testsrc".into(), TrackProblem::BadUrl),
        (
            format!("http://127.0.0.1:{web}/khong-co-anh"),
            TrackProblem::NotPicture,
        ),
        (
            format!("rtsp://quay:{encoded}@127.0.0.1:{closed}/luong"),
            TrackProblem::Offline,
        ),
    ] {
        studio.set_picture("tcp", &url);
        studio.problem("tcp", problem).await;
        assert!(studio.track("tcp").on);
    }
    studio.set_picture("tcp", &good);
    studio.state("tcp", TrackState::Following).await;
    for (feed, problem) in [
        (Feed::Missing, TrackProblem::Missing),
        (Feed::Garbage, TrackProblem::NotPicture),
        (
            Feed::Login("quay".into(), secret.into()),
            TrackProblem::Login,
        ),
        (
            Feed::Redirect("http://192.0.2.9/a.jpg".into()),
            TrackProblem::Moved,
        ),
        (Feed::Hang, TrackProblem::Silent),
        (Feed::Frozen, TrackProblem::Frozen),
        (Feed::Slow(Duration::from_millis(450)), TrackProblem::Slow),
    ] {
        studio.feed("tcp", feed.clone());
        studio.problem("tcp", problem).await;
        if matches!(feed, Feed::Login(..)) {
            studio.set_picture("tcp", good.replace("//", &format!("//quay:{encoded}@")));
            studio.state("tcp", TrackState::Following).await;
        }
        studio.feed("tcp", Feed::Live);
        studio.state("tcp", TrackState::Following).await;
    }
    // Bộ nhận diện hỏng giữa chừng thì tự làm lại.
    studio.trouble.crash.store(true, Ordering::Relaxed);
    studio.problem("tcp", TrackProblem::DetectorHung).await;
    studio.trouble.crash.store(false, Ordering::Relaxed);
    studio.state("tcp", TrackState::Following).await;

    let view = serde_json::to_string(&*studio.ptz.view()).unwrap();
    for text in [view, studio.log()] {
        assert!(
            !text.contains("s3cr3t") && !text.contains("127.0.0.1"),
            "{text}"
        );
    }
}

/// BR-25: vào Mock Mode thì tự bám tắt hẳn, không đọc hình và không gửi gì nữa.
#[tokio::test(flavor = "multi_thread")]
async fn mock_mode_reads_no_picture() {
    let studio = studio().await;
    studio.people(&[Person::new(20.0, 0.0)]);
    for id in ALL {
        studio.on(id);
        studio.state(id, TrackState::Following).await;
    }
    let state = studio.rig.connection.view().borrow().vmix.clone().unwrap();
    let info = MockInfo {
        name: "thử".into(),
        saved_at: 0,
    };
    // Vào thẳng mà không gọi `leave` trước, để thử cả chốt lẫn việc tự tắt.
    studio.rig.connection.show_mock(info, state);
    for id in ALL {
        studio.wait("tự tắt", |s| !s.track(id).on).await;
        let refused = studio.ptz.track(Some(id), Some(true));
        assert_eq!(refused.unwrap_err().outcome, Outcome::Mock);
    }
    sleep(Duration::from_millis(300)).await;
    let count = |s: &Studio| {
        let pictures =
            [Wire::Sony, Wire::Udp, Wire::Tcp].map(|w| s.devices.camera(w, |c| c.pictures));
        (
            pictures,
            s.devices.seen().len(),
            s.rig.sent().len(),
            s.trouble.frames.load(Ordering::Relaxed),
        )
    };
    let before = count(&studio);
    sleep(Duration::from_millis(1500)).await;
    assert_eq!(
        count(&studio),
        before,
        "Mock Mode vẫn đọc hình hoặc vẫn gửi"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_from_two_places_do_not_undo_each_other() {
    let studio = studio().await;
    let ptz = &studio.ptz;
    let edit = |edit| ptz.command(Some("tcp"), Source::Tablet, PtzCommand::TrackEdit(edit));
    edit(TrackEdit {
        on_air: Some(TrackOnAir::Normal),
        ..TrackEdit::default()
    })
    .await
    .unwrap();
    edit(TrackEdit {
        lost: Some(TrackLost::Preset),
        ..TrackEdit::default()
    })
    .await
    .unwrap();
    edit(TrackEdit {
        lost_preset: Some(99),
        ..TrackEdit::default()
    })
    .await
    .unwrap();
    let track = ptz.setup().cameras[2].track.clone();
    assert_eq!(
        (track.on_air, track.lost, track.lost_preset),
        (TrackOnAir::Normal, TrackLost::Preset, 8)
    );
    // Bấm hai lần trước khi giao diện kịp vẽ lại: trở về như cũ.
    for on in [true, false, true] {
        ptz.track(Some("tcp"), None).unwrap();
        assert_eq!(studio.track("tcp").on, on);
    }
    ptz.command(None, Source::Midi, PtzCommand::Track(None))
        .await
        .unwrap();
    assert!(
        studio.track("sony").on,
        "không nói camera nào thì là camera đang chọn"
    );
    // Xóa địa chỉ hình thì tắt, và không bật lại được.
    studio.set_picture("tcp", "");
    assert!(!studio.track("tcp").on);
    assert_eq!(
        ptz.track(Some("tcp"), Some(true)).unwrap_err().outcome,
        Outcome::NoPicture
    );
    // Mở app lần sau thì luôn tắt.
    let again = Ptz::spawn(
        &studio.rig.player,
        &studio.rig.connection,
        Some(studio.dir.path()),
        LIMIT,
    );
    assert!(again.view().cameras.iter().all(|c| !c.track.on));
    assert!(again.view().cameras[0].track.ready);
}

/// Camera RTSP qua ffmpeg (ở đây là `fake-ffmpeg`): bám được, hình đứng thì dừng, và ffmpeg chết thì
/// app tự mở lại.
#[tokio::test(flavor = "multi_thread")]
async fn follows_through_rtsp_and_recovers_when_ffmpeg_dies() {
    let studio = studio().await;
    let host = Person::new(16.0, 0.0);
    studio.people(&[host]);
    studio.set_picture(
        "udp",
        format!("rtsp://127.0.0.1:{}/udp", studio.devices.ports.rtsp),
    );
    studio.on("udp");
    studio
        .wait("mặt vào giữa", |s| s.offset("udp", &host).abs() < 0.1)
        .await;
    // Máy camera ngắt giữa chừng: ffmpeg thoát, app nói lý do rồi tự nối lại.
    studio.feed("udp", Feed::Missing);
    studio
        .wait("báo lỗi", |s| s.track("udp").state == TrackState::Failed)
        .await;
    studio.feed("udp", Feed::Live);
    studio.state("udp", TrackState::Following).await;
    // Luồng đứng khi đang quay.
    let runner = host.walking(Walk::Go {
        to: 400.0,
        speed: 7.0,
    });
    studio.people(&[runner]);
    studio.wait("đang quay", |s| s.moving("udp")).await;
    sleep(Duration::from_millis(500)).await;
    let begun = Instant::now();
    studio.feed("udp", Feed::Hang);
    let after = studio.stopped("udp", begun).await;
    println!("RTSP đứng: dừng sau {after:?}");
    assert!(after < LIMIT, "{after:?}");
}
