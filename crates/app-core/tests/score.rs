//! Bảng tỷ số và ticker với vMix giả lập: gửi gì, khi nào gửi lại, và giữ được gì qua lần mở sau.

mod common;

use std::{fs, path::Path, time::Duration};

use app_core::{
    Outcome, ScoreEdit, ScoreField, ScoreOrder as Order, ScoreSide as Side, Scoreboard, Source,
    TickerOrder, TickerTitle, TitleEdit, TitleTarget,
};
use common::{Rig, input, key, rig};
use score::{ClockOrder, Refused, Sport, TickerMode};
use tokio::time::sleep;
use vmix::VmixState;
use vmix_sim::SimOptions;

const BOARD: u32 = 15;
const NEWS: u32 = 16;

async fn board(options: SimOptions, folder: Option<&Path>) -> (Rig, Scoreboard) {
    let rig = rig(options, None).await;
    let board = open(&rig, folder);
    (rig, board)
}

fn open(rig: &Rig, folder: Option<&Path>) -> Scoreboard {
    Scoreboard::spawn(
        &rig.player,
        &rig.connection,
        folder,
        Duration::from_millis(300),
    )
}

fn add(side: Side, value: i16) -> Order {
    Order::Add { side, value }
}

fn attach(board: &Scoreboard) -> TitleTarget {
    let edit = TitleEdit::Add {
        input: input(BOARD),
    };
    board.edit_titles(Source::App, edit).unwrap();
    board.titles().titles[0].target.clone()
}

fn field(rig: &Rig, number: u32, name: &str) -> String {
    let mut value = String::new();
    rig.sim
        .change(|show| value = show.field(number as usize, name).unwrap().to_owned());
    value
}

async fn becomes(rig: &Rig, number: u32, name: &str, wanted: &str) {
    for _ in 0..500 {
        if field(rig, number, name) == wanted {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(field(rig, number, name), wanted, "{name}");
}

/// Các lệnh title đã nhận, dạng `SetText HomeScore.Text=1`.
fn titles_sent(rig: &Rig) -> Vec<String> {
    let lines = rig
        .sent()
        .into_iter()
        .filter(|line| line.starts_with("Set"));
    let part = |line: &str, name: &str| {
        let found = line.split('&').find_map(|p| p.strip_prefix(name));
        found.unwrap_or_default().to_owned()
    };
    lines
        .map(|line| {
            let function = line.split('&').next().unwrap().to_owned();
            let (name, value) = (part(&line, "SelectedName="), part(&line, "Value="));
            format!("{function} {name}={value}")
        })
        .collect()
}

async fn settled(rig: &Rig) -> usize {
    let mut last = usize::MAX;
    loop {
        let now = titles_sent(rig).len();
        if now == last {
            return now;
        }
        last = now;
        sleep(Duration::from_millis(150)).await;
    }
}

#[tokio::test]
async fn maps_a_title_and_sends_only_what_changes() {
    let (rig, board) = board(SimOptions::default(), None).await;
    let target = attach(&board);
    assert_eq!(target.input.as_ref().unwrap().title, "Bảng tỷ số");
    assert_eq!(target.map.len(), 12, "{:?}", target.map);
    assert_eq!(target.map[&ScoreField::HomeColor], "HomeColor.Fill.Color");
    becomes(&rig, BOARD, "HomeName.Text", "Đội A").await;
    becomes(&rig, BOARD, "AwayColor.Fill.Color", "#ea580c").await;
    becomes(&rig, BOARD, "Clock.Text", "00:00").await;
    becomes(&rig, BOARD, "Period.Text", "Hiệp 1").await;
    let first = settled(&rig).await;
    assert_eq!(first, 12, "mỗi trường một lần");

    // Không đổi gì thì không gửi gì (FR-62).
    let team = |name: &str| ScoreEdit::Team {
        side: Side::Home,
        name: Some(name.into()),
        code: None,
        color: None,
    };
    board.edit(Source::App, team("Đội A"));
    sleep(Duration::from_millis(200)).await;
    assert_eq!(titles_sent(&rig).len(), first);
    board.order(Source::Tablet, add(Side::Home, 1)).unwrap();
    becomes(&rig, BOARD, "HomeScore.Text", "1").await;
    settled(&rig).await;
    assert_eq!(titles_sent(&rig)[first..], ["SetText HomeScore.Text=1"]);

    // Chữ có ký tự đặc biệt tới nơi nguyên vẹn, xóa tên thì title cũng trống.
    let odd = "A & B <b>\"50%\" + 'x' #1";
    board.edit(Source::App, team(odd));
    becomes(&rig, BOARD, "HomeName.Text", odd).await;
    board.edit(Source::App, team(""));
    becomes(&rig, BOARD, "HomeName.Text", "").await;
}

/// Hai máy cùng bấm, và bấm nhanh hơn vMix trả lời: không lần nào bị mất, vMix tới đúng số cuối.
#[tokio::test(flavor = "multi_thread")]
async fn every_press_counts_even_when_vmix_is_slow() {
    let options = SimOptions {
        delay: Duration::from_millis(60),
        ..Default::default()
    };
    let (rig, board) = board(options, None).await;
    attach(&board);
    let presses = (0..40).map(|n| {
        let board = board.clone();
        let source = [Source::Tablet, Source::App][n % 2];
        tokio::spawn(async move { board.order(source, add(Side::Home, 1)).unwrap() })
    });
    for press in presses.collect::<Vec<_>>() {
        press.await.unwrap();
    }
    assert_eq!(board.view().game.score, [40, 0]);
    becomes(&rig, BOARD, "HomeScore.Text", "40").await;
    settled(&rig).await;
    let scores = titles_sent(&rig)
        .iter()
        .filter(|line| line.contains("HomeScore"))
        .count();
    assert!(
        scores < 12,
        "gửi dồn {scores} lần thay vì chỉ giá trị mới nhất"
    );
    assert_eq!(field(&rig, BOARD, "HomeScore.Text"), "40");
}

#[tokio::test]
async fn a_lost_value_is_sent_again_with_the_newest_one() {
    let (rig, board) = board(SimOptions::default(), None).await;
    attach(&board);
    settled(&rig).await;
    // vMix nhận lệnh rồi im lặng: không biết đã đổi chữ hay chưa.
    rig.sim.stall(Some("SetText"));
    board.order(Source::App, add(Side::Away, 1)).unwrap();
    sleep(Duration::from_millis(500)).await;
    assert_eq!(
        board.titles().titles[0].problem.as_ref().unwrap().outcome,
        Outcome::Unknown
    );
    board.order(Source::App, add(Side::Away, 1)).unwrap();
    rig.sim.stall(None);
    becomes(&rig, BOARD, "AwayScore.Text", "2").await;
    settled(&rig).await;
    assert_eq!(
        titles_sent(&rig).last().unwrap(),
        "SetText AwayScore.Text=2"
    );
    assert_eq!(board.titles().titles[0].problem, None);
}

/// Trường không có trong title: báo rõ, không gửi lặp lại mỗi giây, và không cản trường khác.
#[tokio::test]
async fn a_wrong_field_is_reported_once_and_does_not_block_the_rest() {
    let (rig, board) = board(SimOptions::default(), None).await;
    let id = attach(&board).id;
    let map = |field, name: &str| TitleEdit::Map {
        id: id.clone(),
        field,
        name: name.into(),
    };
    settled(&rig).await;
    let wrong = map(ScoreField::Status, "Sai tên.Text");
    board.edit_titles(Source::App, wrong).unwrap();
    board.order(Source::App, add(Side::Home, 1)).unwrap();
    becomes(&rig, BOARD, "HomeScore.Text", "1").await;
    sleep(Duration::from_millis(1300)).await;
    let tries = || {
        titles_sent(&rig)
            .iter()
            .filter(|l| l.contains("Sai"))
            .count()
    };
    assert_eq!(tries(), 1, "{:?}", titles_sent(&rig));
    let problem = board.titles().titles[0].problem.clone().unwrap();
    assert_eq!(problem.outcome, Outcome::Rejected);
    assert!(problem.detail.contains("Sai tên.Text"), "{problem:?}");
    // Trường khác gửi được thì lỗi này vẫn còn đó.
    board.order(Source::App, add(Side::Home, 1)).unwrap();
    becomes(&rig, BOARD, "HomeScore.Text", "2").await;
    settled(&rig).await;
    assert!(board.titles().titles[0].problem.is_some());
    // Bỏ ánh xạ sai thì hết lỗi ở lần gửi kế.
    board
        .edit_titles(Source::App, map(ScoreField::Status, ""))
        .unwrap();
    board.order(Source::App, add(Side::Home, 1)).unwrap();
    becomes(&rig, BOARD, "HomeScore.Text", "3").await;
    settled(&rig).await;
    assert_eq!(board.titles().titles[0].problem, None);
    let unknown = TitleEdit::Remove { id: "khác".into() };
    assert!(board.edit_titles(Source::App, unknown).is_err());
}

#[tokio::test]
async fn a_title_that_comes_back_gets_every_field_again() {
    let (rig, board) = board(SimOptions::default(), None).await;
    attach(&board);
    let first = settled(&rig).await;
    // Xóa title khỏi vMix rồi thêm lại: cùng khóa nhưng mọi trường đã về trống.
    let mut taken = Vec::new();
    rig.sim
        .change(|show| taken = show.inputs.split_off(BOARD as usize - 1));
    let there = |v: &VmixState| v.inputs.iter().any(|i| i.key == key(BOARD));
    rig.vmix("title biến mất", |v| !there(v)).await;
    sleep(Duration::from_millis(50)).await;
    let problem = board.titles().titles[0].problem.clone();
    assert_eq!(problem.unwrap().outcome, Outcome::MissingInput);
    board.order(Source::App, add(Side::Home, 1)).unwrap();
    sleep(Duration::from_millis(200)).await;
    assert_eq!(
        titles_sent(&rig).len(),
        first,
        "title không có thì không gửi"
    );
    for value in &mut taken[0].fields {
        value.2.clear();
    }
    rig.sim.change(|show| show.inputs.append(&mut taken));
    becomes(&rig, BOARD, "HomeScore.Text", "1").await;
    becomes(&rig, BOARD, "AwayName.Text", "Đội B").await;
    assert_eq!(settled(&rig).await, 2 * first);
    assert_eq!(board.titles().titles[0].problem, None);
    // Người dùng bấm "Gửi lại tới vMix".
    board.resend();
    becomes(&rig, BOARD, "HomeScore.Text", "1").await;
    for _ in 0..100 {
        if titles_sent(&rig).len() == 3 * first {
            break;
        }
        sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(titles_sent(&rig).len(), 3 * first);
}

#[tokio::test]
async fn a_restarted_vmix_gets_every_field_again() {
    let (rig, board) = board(SimOptions::default(), None).await;
    attach(&board);
    settled(&rig).await;
    let Rig {
        sim,
        connection,
        player,
    } = rig;
    let (http_port, push_port) = (sim.http_port, sim.push_port);
    drop(sim);
    board.order(Source::App, add(Side::Home, 1)).unwrap();
    sleep(Duration::from_millis(400)).await;
    let mut options = SimOptions {
        http_port,
        push_port,
        ..Default::default()
    };
    let sim = loop {
        match vmix_sim::Sim::start(options) {
            Ok(sim) => break sim,
            // Windows trả cổng chậm một chút.
            Err(_) => sleep(Duration::from_millis(50)).await,
        }
        options = SimOptions {
            http_port,
            push_port,
            ..Default::default()
        };
    };
    let rig = Rig {
        sim,
        connection,
        player,
    };
    becomes(&rig, BOARD, "HomeScore.Text", "1").await;
    becomes(&rig, BOARD, "AwayName.Text", "Đội B").await;
    becomes(&rig, BOARD, "Period.Text", "Hiệp 1").await;
}

#[tokio::test]
async fn a_real_vmix_and_mock_mode_get_nothing() {
    let options = SimOptions {
        pose_as_real: true,
        ..Default::default()
    };
    let (rig, board) = board(options, None).await;
    attach(&board);
    board.order(Source::App, add(Side::Home, 1)).unwrap();
    board
        .order(
            Source::App,
            Order::Clock {
                order: ClockOrder::Start,
            },
        )
        .unwrap();
    sleep(Duration::from_millis(1300)).await;
    assert_eq!(titles_sent(&rig), Vec::<String>::new());
    assert_eq!(board.titles().closed, Some(Outcome::Locked));
    let state = rig.connection.view().borrow().vmix.clone().unwrap();
    let info = app_core::MockInfo {
        name: "x".into(),
        saved_at: 0,
    };
    rig.connection.show_mock(info, state);
    board.order(Source::App, add(Side::Home, 1)).unwrap();
    sleep(Duration::from_millis(300)).await;
    assert_eq!(board.titles().closed, Some(Outcome::Mock));
    assert_eq!(titles_sent(&rig), Vec::<String>::new());
}

#[tokio::test]
async fn the_clock_reaches_the_title_once_a_second() {
    let (rig, board) = board(SimOptions::default(), None).await;
    board.edit(
        Source::App,
        ScoreEdit::Sport {
            sport: Sport::Basketball,
        },
    );
    attach(&board);
    becomes(&rig, BOARD, "Clock.Text", "10:00").await;
    let before = settled(&rig).await;
    board
        .order(
            Source::App,
            Order::Clock {
                order: ClockOrder::Start,
            },
        )
        .unwrap();
    sleep(Duration::from_millis(3300)).await;
    board
        .order(
            Source::App,
            Order::Clock {
                order: ClockOrder::Stop,
            },
        )
        .unwrap();
    settled(&rig).await;
    let sent = titles_sent(&rig)[before..].to_vec();
    let wanted =
        ["09:59", "09:58", "09:57"].map(|t| format!("SetText Clock.Text={t}").replace(':', "%3A"));
    assert_eq!(sent, wanted);
    // Hết giờ thì tự dừng ở 00:00.
    board
        .order(Source::App, Order::ClockSet { ms: 900 })
        .unwrap();
    board
        .order(
            Source::App,
            Order::Clock {
                order: ClockOrder::Start,
            },
        )
        .unwrap();
    becomes(&rig, BOARD, "Clock.Text", "00:00").await;
    sleep(Duration::from_millis(50)).await;
    assert!(!board.view().clock.unwrap().running);
}

#[tokio::test]
async fn everything_survives_a_restart_including_a_running_clock() {
    let dir = tempfile::tempdir().unwrap();
    let (rig, board) = board(SimOptions::default(), Some(dir.path())).await;
    board.edit(
        Source::App,
        ScoreEdit::Sport {
            sport: Sport::Handball,
        },
    );
    board.order(Source::App, add(Side::Home, 1)).unwrap();
    board
        .order(Source::App, Order::ClockSet { ms: 100_000 })
        .unwrap();
    board
        .order(
            Source::App,
            Order::Clock {
                order: ClockOrder::Start,
            },
        )
        .unwrap();
    let text = "Tin 1".to_owned();
    board
        .order_ticker(Source::App, TickerOrder::Add { text })
        .unwrap();
    attach(&board);
    board.close();
    let before = board.view();
    drop(board);
    sleep(Duration::from_millis(1100)).await;
    let again = open(&rig, Some(dir.path()));
    let after = again.view();
    assert_eq!((after.game.score, after.sport), ([1, 0], Sport::Handball));
    let clock = after.clock.unwrap();
    let passed = clock.shown_ms - before.clock.unwrap().shown_ms;
    assert!(clock.running && (1000..2500).contains(&passed), "{passed}");
    assert_eq!(again.ticker().lines, ["Tin 1"]);
    assert_eq!(again.titles().titles.len(), 1);
    // Lịch sử hoàn tác cũng còn: lùi qua lần đặt đồng hồ, rồi tới bàn thắng.
    again.order(Source::App, Order::Undo).unwrap();
    again.order(Source::App, Order::Undo).unwrap();
    assert_eq!(again.view().game.score, [0, 0]);
    again.close();
    // File hỏng thì vẫn mở được, và bản hỏng không bị mất.
    fs::write(dir.path().join("score.json"), "{hỏng").unwrap();
    let fresh = open(&rig, Some(dir.path()));
    assert_eq!(fresh.view().sport, Sport::Football);
    assert!(dir.path().join("score.json.bad").exists());
}

fn picture() -> Vec<u8> {
    // PNG 1×1.
    let hex = "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d49444154789c63f8cfc0f01f0005000\
1ff89993d1d0000000049454e44ae426082";
    let hex: Vec<u8> = hex.bytes().filter(u8::is_ascii_hexdigit).collect();
    let byte = |pair: &[u8]| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap();
    hex.chunks(2).map(byte).collect()
}

#[tokio::test]
async fn logos_are_re_encoded_copies_and_never_paths() {
    let dir = tempfile::tempdir().unwrap();
    let (rig, board) = board(SimOptions::default(), Some(dir.path())).await;
    assert!(!board.set_logo(Side::Home, b"<svg onload='x'/>"));
    assert!(!board.set_logo(Side::Home, b""));
    assert!(board.set_logo(Side::Home, &picture()), "PNG hợp lệ");
    let name = board.view().teams[0].logo.clone().unwrap();
    assert!(board.logo(Side::Home).unwrap().starts_with(b"\x89PNG"));
    assert_eq!(board.logo(Side::Away), None);
    attach(&board);
    let path = dir.path().join("logos").join(format!("{name}.png"));
    becomes(&rig, BOARD, "HomeLogo.Source", &path.to_string_lossy()).await;
    board.edit(Source::App, ScoreEdit::ClearLogo { side: Side::Home });
    becomes(&rig, BOARD, "HomeLogo.Source", "").await;
    board.close();
    // Sửa tay score.json để trỏ ra ngoài thư mục logo thì bị bỏ.
    let file = dir.path().join("score.json");
    let text = fs::read_to_string(&file).unwrap();
    let text = text.replacen("\"logo\": null", "\"logo\": \"../../web-access\"", 1);
    assert!(text.contains("web-access"));
    fs::write(&file, text).unwrap();
    let again = open(&rig, Some(dir.path()));
    assert_eq!(again.view().teams[0].logo, None);
    assert_eq!(again.logo(Side::Home), None);
}

#[tokio::test]
async fn the_ticker_follows_the_score_and_flips_in_the_title() {
    let (rig, board) = board(SimOptions::default(), None).await;
    let title = TickerTitle {
        input: input(NEWS),
        name: "Message.Text".into(),
    };
    board.set_ticker_title(Source::App, Some(title));
    let does = |order| board.order_ticker(Source::Tablet, order).unwrap();
    does(TickerOrder::Add {
        text: "Mưa lớn ở miền Trung".into(),
    });
    does(TickerOrder::Score { on: true });
    let first = "Đội A 0–0 Đội B · Hiệp 1   •   Mưa lớn ở miền Trung";
    becomes(&rig, NEWS, "Message.Text", first).await;
    // Đổi tỷ số thì mục đầu đổi theo (FR-64).
    board.order(Source::App, add(Side::Away, 1)).unwrap();
    becomes(&rig, NEWS, "Message.Text", &first.replace("0–0", "0–1")).await;
    // Đồng hồ chạy thì không gửi lại ticker.
    let before = settled(&rig).await;
    board
        .order(
            Source::App,
            Order::Clock {
                order: ClockOrder::Start,
            },
        )
        .unwrap();
    sleep(Duration::from_millis(1300)).await;
    assert_eq!(titles_sent(&rig).len(), before);
    does(TickerOrder::Seconds { seconds: 2 });
    does(TickerOrder::Mode {
        mode: TickerMode::Flip,
    });
    becomes(&rig, NEWS, "Message.Text", "Mưa lớn ở miền Trung").await;
    becomes(&rig, NEWS, "Message.Text", "Đội A 0–1 Đội B · Hiệp 1").await;
    board.set_ticker_title(Source::App, None);
    let after = settled(&rig).await;
    does(TickerOrder::Add {
        text: "Tin nữa".into(),
    });
    sleep(Duration::from_millis(200)).await;
    assert_eq!(titles_sent(&rig).len(), after);
}

#[tokio::test]
async fn refused_orders_change_nothing() {
    let (_rig, board) = board(SimOptions::default(), None).await;
    let mut changes = board.changes();
    changes.mark_unchanged();
    assert_eq!(
        board.order(Source::Api, add(Side::Home, 5)),
        Err(Refused::BadValue)
    );
    assert!(!changes.has_changed().unwrap());
    board.edit(
        Source::App,
        ScoreEdit::Sport {
            sport: Sport::Volleyball,
        },
    );
    let line = |board: &Scoreboard| board.ticker().score;
    for _ in 0..25 {
        board.order(Source::App, add(Side::Home, 1)).unwrap();
    }
    assert_eq!(line(&board), "Đội A 1–0 Đội B (25–0) · Set 1");
    assert_eq!(board.view().status, "Hết set");
    assert_eq!(
        board.order(Source::App, add(Side::Home, 1)),
        Err(Refused::Between)
    );
    assert_eq!(board.data()[&ScoreField::HomeScore], "25");
}
