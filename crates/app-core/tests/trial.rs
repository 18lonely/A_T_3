//! Gói thử vMix, đọc từ vMix giả lập.

use std::{
    io::{Cursor, Read},
    time::Duration,
};

use app_core::{Connection, Endpoint, Logs, Phase, Timing, TrialError, trial_pack};
use tokio::time::timeout;
use vmix_sim::{Sim, SimOptions};
use zip::ZipArchive;

const LOG: &str = r#"{"at":"2026-12-30 19:00:00.000","event":"cue","number":1,"name":"Khách mời bí mật"}
{"at":"2026-12-30 19:00:00.010","event":"command","source":"show","function":"SetText","item":"Bảng tên: Lan","request":"Function=SetText&Input=3&SelectedName=Ten.Text&Value=Lan","outcome":"done","took_ms":4}
{"at":"2026-12-30 19:00:01.000","event":"air","slot":0,"input":{"key":"k","number":3,"title":"Cam Lan"}}
"#;

#[tokio::test(flavor = "multi_thread")]
async fn the_pack_has_everything_but_names() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("phat-2026-12-30.jsonl"), LOG).unwrap();
    let logs = Logs::new(dir.path().into());
    let sim = Sim::start(SimOptions::default()).unwrap();
    let connection = Connection::spawn(Timing::default());
    assert!(matches!(
        trial_pack(&connection, &logs, "9.9.9").await,
        Err(TrialError::Vmix(_))
    ));

    let mut view = connection.view();
    connection.connect(Endpoint {
        host: "127.0.0.1".into(),
        http_port: sim.http_port,
        push_port: sim.push_port.unwrap(),
    });
    let connected = view.wait_for(|v| v.phase == Phase::Connected && v.live_tally);
    let connected = timeout(Duration::from_secs(8), connected).await.unwrap();
    let state = connected.unwrap().vmix.clone().unwrap();

    let pack = trial_pack(&connection, &logs, "9.9.9").await.unwrap();
    let mut zip = ZipArchive::new(Cursor::new(pack)).unwrap();
    let mut read = |name: &str| {
        let mut text = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    };
    let about = read("thong-tin.txt");
    assert!(
        about.contains("App: 9.9.9") && about.contains("vMix giả lập: có"),
        "{about}"
    );
    let xml = read("vmix.xml");
    let commands = read("nhat-ky-lenh-2026-12-30.csv");
    let air = read("nhat-ky-phat-2026-12-30.csv");
    assert!(commands.contains("cue 1"), "{commands}");
    assert!(
        commands.contains("SelectedName=Ten.Text&Value=[che]"),
        "{commands}"
    );
    assert!(air.contains(";0;3;"), "{air}");
    for text in [&about, &commands, &air, &xml] {
        assert!(!text.contains("Lan") && !text.contains("bí mật"), "{text}");
    }
    // Tên một từ như `Replay` trùng với tên loại input của vMix, là thứ được giữ lại.
    for input in state.inputs.iter().filter(|i| i.title.contains(' ')) {
        assert!(!xml.contains(&input.title), "{} còn trong XML", input.title);
    }
    let hidden = vmix::parse_state(&xml).unwrap();
    assert_eq!(hidden.inputs.len(), state.inputs.len());
}
