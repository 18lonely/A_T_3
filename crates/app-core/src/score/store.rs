//! `score.json`, `ticker.json` và thư mục logo.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::Duration,
};

use plan_store::write_atomic;

use super::{Board, Live, Team, TickerBoard, color, line, wall_ms};
use crate::json_file::JsonFile;

const LOGOS: &str = "logos";
/// Ảnh chụp từ điện thoại cũng ít khi quá mức này.
const MAX_PICTURE: usize = 16 * 1024 * 1024;

enum Job {
    Write(Box<(Board, TickerBoard)>),
    Flush(mpsc::Sender<()>),
}

/// Ghi xuống đĩa ở một luồng riêng. Ổ đĩa chậm không làm nút bấm bị trễ.
pub(super) struct Saver(Option<mpsc::Sender<Job>>);

/// Đọc trạng thái lần trước. File hỏng thì giữ lại bản hỏng và dùng giá trị mặc định.
pub(super) fn load(folder: Option<&Path>) -> (Saver, Live) {
    let (score_file, mut board) = JsonFile::open::<Board>(folder, "score.json");
    let (ticker_file, mut ticker) = JsonFile::open::<TickerBoard>(folder, "ticker.json");
    board.game = board.game.tidy();
    board.teams = board.teams.map(tidy);
    ticker.ticker = ticker.ticker.tidy();
    // Hết giờ lúc app đang tắt thì đồng hồ dừng ở 0.
    board.game.clock.settle(wall_ms());
    let live = Live { board, ticker };
    if folder.is_none() {
        return (Saver(None), live);
    }
    let (jobs, inbox) = mpsc::channel::<Job>();
    thread::spawn(move || {
        let mut last: Option<Box<(Board, TickerBoard)>> = None;
        while let Ok(job) = inbox.recv() {
            let mut next = None;
            let mut waiting = Vec::new();
            // Bấm nhanh hơn ổ đĩa thì chỉ cần ghi bản mới nhất.
            for job in std::iter::once(job).chain(inbox.try_iter()) {
                match job {
                    Job::Write(state) => next = Some(state),
                    Job::Flush(done) => waiting.push(done),
                }
            }
            if let Some(next) = next {
                let same = |check: fn(&(Board, TickerBoard), &(Board, TickerBoard)) -> bool| {
                    last.as_ref().is_some_and(|last| check(last, &next))
                };
                if !same(|a, b| a.0 == b.0) {
                    score_file.save(&next.0);
                }
                if !same(|a, b| a.1 == b.1) {
                    ticker_file.save(&next.1);
                }
                last = Some(next);
            }
            for done in waiting {
                let _ = done.send(());
            }
        }
    });
    (Saver(Some(jobs)), live)
}

fn tidy(team: Team) -> Team {
    Team {
        name: line(&team.name, super::NAME),
        code: line(&team.code, super::CODE),
        color: color(&team.color).unwrap_or(Team::default().color),
        logo: team.logo.filter(|name| logo_name(name)),
    }
}

impl Saver {
    /// `now` là đồng hồ của app. File ghi theo giờ hệ thống, để lần mở sau hiểu được.
    pub fn save(&self, live: &Live, now: i64) {
        let Some(jobs) = &self.0 else { return };
        let mut board = live.board.clone();
        let shift = wall_ms() - now;
        for clock in board.game.clocks() {
            clock.since = clock.since.map(|since| since + shift);
        }
        let _ = jobs.send(Job::Write(Box::new((board, live.ticker.clone()))));
    }

    pub fn flush(&self, at_most: Duration) {
        let Some(jobs) = &self.0 else { return };
        let (done, wait) = mpsc::channel();
        let _ = jobs.send(Job::Flush(done));
        if wait.recv_timeout(at_most) == Err(RecvTimeoutError::Timeout) {
            eprintln!("chưa ghi xong tỷ số xuống đĩa");
        }
    }
}

/// 16 chữ số hex, do [`keep_logo`] đặt.
pub(super) fn logo_name(name: &str) -> bool {
    name.len() == 16 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(super) fn logo_file(folder: &Path, name: &str) -> PathBuf {
    folder.join(LOGOS).join(format!("{name}.png"))
}

/// Ghi lại ảnh thành PNG trong thư mục của app. Trả về tên file, tính từ nội dung.
pub(super) fn keep_logo(folder: &Path, picture: &[u8]) -> Option<String> {
    if picture.len() > MAX_PICTURE {
        return None;
    }
    let png: Arc<[u8]> = ::thumbs::logo(picture)?.into();
    let hash = png.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    let name = format!("{hash:016x}");
    let path = logo_file(folder, &name);
    fs::create_dir_all(path.parent()?).ok()?;
    write_atomic(&path, &png).ok()?;
    Some(name)
}
