//! Đường nối RTSP, SRT và vòng đời của ffmpeg, với `fake-ffmpeg` và camera giả lập. Chạy riêng crate
//! này thì cần `cargo build -p device-sim` trước.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use device_sim::{DeviceSim, Feed, Ports, Wire};
use outbound::{Exit, PictureFault, Refusal, Shape, Video};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    time::{sleep, timeout},
};

const SHAPE: Shape = Shape {
    width: 320,
    height: 180,
    rate: 5,
};

/// Nằm cạnh các chương trình khác của `target`.
fn fake() -> PathBuf {
    let own = std::env::current_exe().unwrap();
    let mut folders = own.ancestors().skip(1);
    let found = folders.find_map(|folder| {
        let path = folder.join("fake-ffmpeg.exe");
        path.exists().then_some(path)
    });
    found.expect("chạy `cargo build -p device-sim` trước")
}

fn exit() -> Exit {
    Exit::new(|| false)
}

async fn frame(video: &mut Video) -> Result<Vec<u8>, PictureFault> {
    let next = timeout(Duration::from_secs(5), video.next()).await;
    next.expect("không có khung nào").map(|still| still.pixels)
}

/// Tiến trình còn sống hay không.
fn alive(id: u32) -> bool {
    let list = std::process::Command::new("tasklist")
        .args(["/fi", &format!("PID eq {id}"), "/nh", "/fo", "csv"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&list.stdout).contains(&format!("\"{id}\""))
}

async fn dies(id: u32) -> Duration {
    let begun = Instant::now();
    while alive(id) {
        assert!(begun.elapsed() < Duration::from_secs(5), "ffmpeg vẫn sống");
        sleep(Duration::from_millis(20)).await;
    }
    begun.elapsed()
}

#[tokio::test(flavor = "multi_thread")]
async fn frames_come_through_the_relay_and_the_process_dies_with_it() {
    let sim = DeviceSim::start(Ports::default()).unwrap();
    let (rtsp, srt) = (sim.ports.rtsp, sim.ports.srt);
    for url in [
        format!("rtsp://127.0.0.1:{rtsp}/tcp"),
        format!("srt://127.0.0.1:{srt}?streamid=tcp&mode=listener"),
    ] {
        let mut video = exit().video(&fake(), &url, SHAPE).await.unwrap();
        let first = frame(&mut video).await.unwrap();
        assert_eq!(first.len(), 320 * 180 * 3);
        assert_ne!(first, frame(&mut video).await.unwrap(), "hình phải mới");
        let id = video.id().unwrap();
        assert!(alive(id));
        drop(video);
        println!("tắt sau {:?}", dies(id).await);
    }
    // ffmpeg không bao giờ biết địa chỉ camera: camera chỉ thấy cổng trung gian của app.
    let asked: Vec<_> = sim
        .seen()
        .into_iter()
        .filter(|s| s.device == "rtsp")
        .collect();
    assert!(!asked.is_empty());
    for ask in asked {
        let text = String::from_utf8(ask.bytes).unwrap();
        assert!(!text.contains(&format!(":{rtsp}/")), "{text}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn says_why_and_never_follows_a_redirect() {
    let sim = DeviceSim::start(Ports::default()).unwrap();
    let other = DeviceSim::start(Ports::default()).unwrap();
    let port = sim.ports.rtsp;
    let url = format!("rtsp://127.0.0.1:{port}/tcp");
    let wrong = format!("rtsp://may%20quay:sai@127.0.0.1:{port}/tcp");
    let right = format!("rtsp://may%20quay:bi%3Amat@127.0.0.1:{port}/tcp");
    let place = format!("rtsp://127.0.0.1:{}/tcp", other.ports.rtsp);
    let door = Feed::Login("may quay".into(), "bi:mat".into());
    for (feed, url, why) in [
        (Feed::Redirect(place), &url, PictureFault::Moved),
        (Feed::Missing, &url, PictureFault::Missing),
        (door.clone(), &url, PictureFault::Login),
        (door, &wrong, PictureFault::Login),
    ] {
        sim.camera(Wire::Tcp, |c| c.feed = feed.clone());
        let mut video = exit().video(&fake(), url, SHAPE).await.unwrap();
        assert_eq!(frame(&mut video).await, Err(why), "{feed:?}");
    }
    assert!(other.seen().is_empty(), "đã đi theo chuyển hướng");
    let mut video = exit().video(&fake(), &right, SHAPE).await.unwrap();
    assert!(frame(&mut video).await.is_ok(), "đúng mật khẩu thì có hình");

    // Địa chỉ ngoài máy và địa chỉ xấu bị chặn trước khi chạy ffmpeg.
    for (url, why) in [
        ("rtsp://192.0.2.1/a", PictureFault::Refused(Refusal::Locked)),
        (
            "rtsp://camera-1/a",
            PictureFault::Refused(Refusal::BadAddress),
        ),
        ("file:///c:/a", PictureFault::BadUrl),
        ("http://127.0.0.1/a", PictureFault::BadUrl),
    ] {
        let opened = exit().video(&fake(), url, SHAPE).await;
        assert_eq!(opened.err(), Some(why), "{url}");
    }
    let missing = PathBuf::from("C:/khong/co/ffmpeg.exe");
    let none = exit().video(&missing, &url, SHAPE).await;
    assert_eq!(none.err(), Some(PictureFault::NoFfmpeg));
}

#[tokio::test(flavor = "multi_thread")]
async fn mock_mode_cuts_a_running_stream() {
    let sim = DeviceSim::start(Ports::default()).unwrap();
    let mock = Arc::<AtomicBool>::default();
    let flag = mock.clone();
    let exit = Exit::new(move || flag.load(Ordering::Relaxed));
    let url = format!("rtsp://127.0.0.1:{}/tcp", sim.ports.rtsp);
    let mut video = exit.video(&fake(), &url, SHAPE).await.unwrap();
    frame(&mut video).await.unwrap();
    mock.store(true, Ordering::Relaxed);
    let cut = Err(PictureFault::Refused(Refusal::Mock));
    assert_eq!(frame(&mut video).await, cut);
    sleep(Duration::from_millis(300)).await;
    let before = sim.camera(Wire::Tcp, |c| c.pictures);
    sleep(Duration::from_millis(500)).await;
    let after = sim.camera(Wire::Tcp, |c| c.pictures);
    assert_eq!(after, before, "vẫn còn đọc hình");
}

/// App bị tắt ngang: bài thử chạy lại chính mình làm "app" rồi giết nó giữa chừng.
#[tokio::test(flavor = "multi_thread")]
async fn a_killed_app_takes_ffmpeg_with_it() {
    if let Ok(url) = std::env::var("GD6_VICTIM") {
        let mut video = exit().video(&fake(), &url, SHAPE).await.unwrap();
        frame(&mut video).await.unwrap();
        println!("\nffmpeg={}", video.id().unwrap());
        loop {
            let _ = video.next().await;
        }
    }
    let sim = DeviceSim::start(Ports::default()).unwrap();
    for hang in [false, true] {
        sim.camera(Wire::Tcp, |c| c.feed = Feed::Live);
        let url = format!("rtsp://127.0.0.1:{}/tcp", sim.ports.rtsp);
        let mut app = tokio::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "a_killed_app_takes_ffmpeg_with_it",
                "--nocapture",
            ])
            .env("GD6_VICTIM", url)
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(app.stdout.take().unwrap()).lines();
        let id = loop {
            let line = lines.next_line().await.unwrap().expect("app dừng sớm");
            if let Some(id) = line.strip_prefix("ffmpeg=") {
                break id.trim().parse::<u32>().unwrap();
            }
        };
        assert!(alive(id));
        if hang {
            // Không có hình nào tới, nên ffmpeg không tự biết là ống đã đứt.
            sim.camera(Wire::Tcp, |c| c.feed = Feed::Hang);
            sleep(Duration::from_millis(500)).await;
        }
        app.kill().await.unwrap();
        println!("app chết, ffmpeg tắt sau {:?}", dies(id).await);
    }
}
