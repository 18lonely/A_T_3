//! Đầu ra tally với máy nhận giả lập và vMix giả lập trên loopback (F-25, FR-54).

mod common;

use std::time::{Duration, Instant};

use app_core::{MockInfo, Outcome, Protocol, Rule, RuleProblem, TallyOut, TallySetup, When};
use common::{Rig, input, rig};
use device_sim::{DeviceSim, Ports};
use tokio::time::sleep;
use vmix::Tally;
use vmix_sim::SimOptions;

struct Lights {
    rig: Rig,
    devices: DeviceSim,
    out: TallyOut,
    dir: tempfile::TempDir,
}

async fn lights() -> Lights {
    let dir = tempfile::tempdir().unwrap();
    let rig = rig(SimOptions::default(), None).await;
    let out = TallyOut::spawn(&rig.connection, Some(dir.path()));
    Lights {
        rig,
        devices: DeviceSim::start(Ports::default()).unwrap(),
        out,
        dir,
    }
}

/// Mỗi quy tắc theo một input. Trong show mẫu, input 1 ở Program, input 2 ở Preview.
fn rule(id: &str, number: u32, protocol: Protocol, port: u16, text: &str) -> Rule {
    Rule {
        id: id.into(),
        input: Some(input(number)),
        when: When::Both,
        protocol,
        port,
        on: text.into(),
        off: text.into(),
        ..Default::default()
    }
}

impl Lights {
    fn set(&self, on: bool, rules: Vec<Rule>) {
        self.out.set_setup(TallySetup { on, rules });
    }

    fn cut(&self, number: u32) {
        let number = number.to_string();
        self.rig.sim.call("Cut", Some(&number)).unwrap();
    }

    fn texts(&self, device: &str) -> Vec<String> {
        let seen = self.devices.seen().into_iter();
        seen.filter(|s| s.device == device)
            .map(|s| String::from_utf8_lossy(&s.bytes).into_owned())
            .collect()
    }

    async fn expect(&self, device: &str, wanted: &[&str]) {
        let started = Instant::now();
        while self.texts(device).len() < wanted.len() && started.elapsed().as_secs() < 5 {
            sleep(Duration::from_millis(5)).await;
        }
        // Chờ thêm để chắc không có gói thừa.
        sleep(Duration::from_millis(150)).await;
        assert_eq!(self.texts(device), wanted, "{device}");
    }

    async fn state(&self, id: &str, check: impl Fn(&app_core::RuleState) -> bool) {
        let started = Instant::now();
        while !check(&self.out.view().states[id]) {
            let state = &self.out.view().states[id];
            assert!(started.elapsed().as_secs() < 6, "{id}: {state:?}");
            sleep(Duration::from_millis(5)).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn each_change_goes_out_once_and_in_order() {
    let lights = lights().await;
    let ports = lights.devices.ports;
    let text = "{input}:{state}:{tally}";
    let web = format!("http://127.0.0.1:{}/den/{{input}}/{{state}}", ports.web);
    lights.set(
        true,
        vec![
            rule("udp", 3, Protocol::Udp, ports.tally_udp, text),
            rule("tcp", 3, Protocol::Tcp, ports.tally_tcp, text),
            rule("web", 3, Protocol::Http, 0, &web),
        ],
    );
    sleep(Duration::from_millis(200)).await;
    assert!(
        lights.devices.seen().is_empty(),
        "đang tắt thì chưa có gì để gửi"
    );
    for number in [3, 1, 3, 2, 1] {
        lights.cut(number);
        sleep(Duration::from_millis(40)).await;
    }
    // 3 lên Program, sang Preview, lại lên Program, sang Preview, rồi tắt.
    let states = ["program:1", "preview:1", "program:1", "preview:1", "off:0"];
    let wanted = states.map(|state| format!("3:{state}"));
    let wanted: Vec<_> = wanted.iter().map(String::as_str).collect();
    lights.expect("tally-udp", &wanted).await;
    lights.expect("tally-tcp", &wanted).await;
    let paths = ["program", "preview", "program", "preview", "off"];
    let paths = paths.map(|state| format!("GET /den/3/{state}"));
    let paths: Vec<_> = paths.iter().map(String::as_str).collect();
    lights.expect("tally-http", &paths).await;
}

/// TSL và OSC: so từng byte. Bố cục TSL theo tài liệu của TSL Products, xem crate `tally`.
#[tokio::test(flavor = "multi_thread")]
async fn tsl_and_osc_packets_arrive_byte_for_byte() {
    let lights = lights().await;
    let port = lights.devices.ports.tally_udp;
    let tsl = Rule {
        address: 5,
        ..rule("tsl", 2, Protocol::Tsl, port, "")
    };
    lights.set(true, vec![tsl]);
    let hex = || lights.devices.hex("tally-udp");
    let seen = |count| async move {
        for _ in 0..400 {
            if hex().len() >= count {
                break;
            }
            sleep(Duration::from_millis(5)).await;
        }
        hex()
    };
    // "Cam 2 - Dan chuo", đủ 16 ký tự.
    let label = "43 61 6D 20 32 20 2D 20 44 61 6E 20 63 68 75 6F";
    assert_eq!(seen(1).await, [format!("85 32 {label}")]);
    lights.cut(2);
    assert_eq!(seen(2).await[1], format!("85 31 {label}"));
    // Cắt liền hai lần thì app chỉ gửi trạng thái cuối, nên phải chờ từng lần.
    lights.cut(3);
    assert_eq!(seen(3).await[2], format!("85 32 {label}"));
    lights.cut(4);
    assert_eq!(seen(4).await[3], format!("85 30 {label}"));

    let osc = rule("osc", 4, Protocol::Osc, port, "/tally/{input} {tally}");
    lights.set(true, vec![osc]);
    let all = seen(5).await;
    let wanted = "2F 74 61 6C 6C 79 2F 34 00 00 00 00 2C 69 00 00 00 00 00 01";
    assert_eq!(all.last().unwrap(), wanted);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_or_dead_target_only_marks_its_own_rule() {
    let lights = lights().await;
    let ports = lights.devices.ports;
    let dead = {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        socket.local_addr().unwrap().port()
    };
    let web = format!("http://127.0.0.1:{}/cham", ports.web);
    lights.devices.slow_web(Duration::from_secs(5));
    lights.set(
        true,
        vec![
            rule("chết", 3, Protocol::Tcp, dead, "x"),
            rule("chậm", 3, Protocol::Http, 0, &web),
            rule("tốt", 3, Protocol::Udp, ports.tally_udp, "{state}"),
        ],
    );
    sleep(Duration::from_millis(100)).await;
    let started = Instant::now();
    lights.cut(3);
    while lights.texts("tally-udp").is_empty() {
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "bị đích khác chặn"
        );
        sleep(Duration::from_millis(2)).await;
    }
    let failed = |outcome| {
        move |state: &app_core::RuleState| {
            state.problem.as_ref().is_some_and(|p| p.outcome == outcome)
        }
    };
    lights.state("chết", failed(Outcome::DeviceOffline)).await;
    lights.state("chậm", failed(Outcome::DeviceSilent)).await;
    assert_eq!(lights.out.view().states["tốt"].problem, None);
    // Đích sống lại thì dấu lỗi tự hết ở lần gửi kế.
    lights.devices.slow_web(Duration::ZERO);
    lights.cut(1);
    lights.state("chậm", |state| state.problem.is_none()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn conditions_switches_and_the_test_buttons() {
    let lights = lights().await;
    let port = lights.devices.ports.tally_udp;
    let only = |id: &str, when, number| Rule {
        when,
        ..rule(id, number, Protocol::Udp, port, &format!("{id} {{state}}"))
    };
    let rules = vec![only("pgm", When::Program, 1), only("pvw", When::Preview, 2)];
    // Công tắc chung đang tắt: không gửi, nhưng nút thử vẫn chạy.
    lights.set(false, rules.clone());
    lights.cut(3);
    lights.expect("tally-udp", &[]).await;
    lights.out.test("pvw", true).await.unwrap();
    lights.out.test("pvw", false).await.unwrap();
    lights
        .expect("tally-udp", &["pvw preview", "pvw off"])
        .await;
    lights.cut(1);
    lights.cut(2);
    lights.cut(1);
    lights.set(true, rules.clone());
    let mut wanted = vec!["pvw preview", "pvw off", "pgm program", "pvw preview"];
    lights
        .state("pvw", |state| state.lit == Tally::Preview)
        .await;
    // Hai quy tắc hai hàng đợi, nên thứ tự giữa chúng không quan trọng.
    sleep(Duration::from_millis(150)).await;
    let mut seen = lights.texts("tally-udp");
    seen[2..].sort();
    assert_eq!(seen, wanted);
    // Tắt công tắc chung thì tắt đèn đang sáng.
    lights.set(false, rules);
    sleep(Duration::from_millis(150)).await;
    let mut seen = lights.texts("tally-udp");
    seen[2..4].sort();
    seen[4..].sort();
    wanted.extend(["pgm off", "pvw off"]);
    assert_eq!(seen, wanted);
}

#[tokio::test(flavor = "multi_thread")]
async fn repeats_only_when_asked_and_survives_a_restart() {
    let lights = lights().await;
    let ports = lights.devices.ports;
    let quiet = rule("một lần", 1, Protocol::Tcp, ports.tally_tcp, "{state}");
    let steady = Rule {
        repeat: true,
        ..rule("nhắc", 1, Protocol::Udp, ports.tally_udp, "{state}")
    };
    lights.set(true, vec![quiet, steady]);
    sleep(Duration::from_millis(4500)).await;
    assert_eq!(lights.texts("tally-tcp"), ["program"]);
    assert_eq!(lights.texts("tally-udp"), ["program"; 3]);
    let at: Vec<_> = lights
        .devices
        .seen()
        .into_iter()
        .filter(|s| s.device == "tally-udp")
        .map(|s| s.at)
        .collect();
    let gap = at[2] - at[1];
    assert!(
        gap > Duration::from_millis(1900) && gap < Duration::from_millis(2300),
        "{gap:?}"
    );
    let again = TallyOut::spawn(&lights.rig.connection, Some(lights.dir.path()));
    assert_eq!(again.view().setup, lights.out.view().setup);
}

/// Mất vMix thì không còn biết gì đang lên sóng: giữ đèn một lúc rồi tắt.
#[tokio::test(flavor = "multi_thread")]
async fn a_lost_vmix_turns_the_light_off_after_a_moment() {
    let Lights {
        rig,
        devices,
        out,
        dir: _dir,
    } = lights().await;
    let port = devices.ports.tally_udp;
    out.set_setup(TallySetup {
        on: true,
        rules: vec![rule("a", 1, Protocol::Udp, port, "{state}")],
    });
    let texts = || devices.hex("tally-udp").len();
    while texts() < 1 {
        sleep(Duration::from_millis(5)).await;
    }
    let lost = Instant::now();
    drop(rig.sim);
    while texts() < 2 {
        assert!(lost.elapsed() < Duration::from_secs(15));
        sleep(Duration::from_millis(5)).await;
    }
    assert!(
        lost.elapsed() > Duration::from_secs(2),
        "{:?}",
        lost.elapsed()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn mock_mode_and_the_lock_keep_everything_inside() {
    let lights = lights().await;
    let ports = lights.devices.ports;
    let far = |id: &str, host: &str, protocol, text: &str| Rule {
        host: host.into(),
        ..rule(id, 1, protocol, 4000, text)
    };
    let elsewhere = "http://192.0.2.7/{state}";
    let mut rules = vec![
        far("xa", "192.0.2.7", Protocol::Udp, "x"),
        far("tên", "den-tally", Protocol::Tsl, ""),
        far("web", "", Protocol::Http, elsewhere),
        far("osc", "127.0.0.1", Protocol::Osc, "thiếu gạch chéo"),
        rule("gần", 1, Protocol::Udp, ports.tally_udp, "{state}"),
    ];
    lights.set(true, rules.clone());
    let refused = |id: &str| {
        lights.out.view().states[id]
            .problem
            .clone()
            .unwrap()
            .outcome
    };
    lights.expect("tally-udp", &["program"]).await;
    assert_eq!(refused("xa"), Outcome::DeviceLocked);
    assert_eq!(refused("tên"), Outcome::BadAddress);
    assert_eq!(refused("web"), Outcome::DeviceLocked);
    let osc = lights.out.view().states["osc"].missing;
    assert_eq!(osc, Some(RuleProblem::BadOsc));
    for id in ["xa", "tên", "web"] {
        let error = lights.out.test(id, true).await.unwrap_err();
        assert_eq!(error.outcome, refused(id));
    }

    // Vào Mock Mode: tắt đèn trước, rồi im hẳn, kể cả nút thử.
    lights.out.leave(Duration::from_millis(500)).await;
    lights.expect("tally-udp", &["program", "off"]).await;
    let state = lights.rig.connection.view().borrow().vmix.clone().unwrap();
    let info = MockInfo {
        name: "thử".into(),
        saved_at: 0,
    };
    lights.rig.connection.show_mock(info, state);
    lights.rig.view("Mock Mode", |v| v.mock.is_some()).await;
    rules[4].repeat = true;
    lights.set(true, rules);
    let error = lights.out.test("gần", true).await.unwrap_err();
    assert_eq!(error.outcome, Outcome::Mock);
    sleep(Duration::from_millis(2300)).await;
    lights.expect("tally-udp", &["program", "off"]).await;
}
