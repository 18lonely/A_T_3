//! Đồng hồ mức và mã giờ của Replay. vMix chỉ cho đọc qua XML, nên phải hỏi liên tục.
//! Vì vậy chỉ đọc khi có màn hình đang xem (mục 15.6 của đặc tả).

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use tokio::{
    sync::{Notify, watch},
    time::{Instant, sleep, sleep_until},
};
use vmix::{Endpoint, HttpClient, Levels, PUSH_PORT};

use crate::{Connection, ConnectionView, Phase};

/// Mười lần mỗi giây là đủ mượt khi giao diện tự nối giữa hai lần đọc.
const EVERY: Duration = Duration::from_millis(100);
const WHEN_LOST: Duration = Duration::from_millis(500);

#[derive(Clone)]
pub struct LevelReader(Arc<Shared>);

struct Shared {
    connection: watch::Receiver<Arc<ConnectionView>>,
    client: HttpClient,
    latest: watch::Sender<Arc<Levels>>,
    watching: AtomicUsize,
    wake: Notify,
}

/// Còn giữ giá trị này thì app còn đọc đồng hồ mức.
pub struct LevelWatch {
    shared: Arc<Shared>,
    pub latest: watch::Receiver<Arc<Levels>>,
}

impl Drop for LevelWatch {
    fn drop(&mut self) {
        self.shared.watching.fetch_sub(1, Ordering::AcqRel);
    }
}

impl LevelReader {
    /// Phải gọi bên trong một runtime Tokio.
    pub fn spawn(connection: &Connection, timeout: Duration) -> Self {
        let shared = Arc::new(Shared {
            connection: connection.view(),
            client: HttpClient::new(timeout),
            latest: watch::Sender::default(),
            watching: AtomicUsize::new(0),
            wake: Notify::new(),
        });
        tokio::spawn(shared.clone().run());
        Self(shared)
    }

    pub fn watch(&self) -> LevelWatch {
        self.0.watching.fetch_add(1, Ordering::AcqRel);
        self.0.wake.notify_one();
        LevelWatch {
            shared: self.0.clone(),
            latest: self.0.latest.subscribe(),
        }
    }
}

impl Shared {
    fn endpoint(&self) -> Option<Endpoint> {
        let view = self.connection.borrow();
        (view.phase == Phase::Connected).then(|| Endpoint {
            host: view.host.clone(),
            http_port: view.port,
            push_port: PUSH_PORT,
        })
    }

    async fn run(self: Arc<Self>) {
        loop {
            if self.watching.load(Ordering::Acquire) == 0 {
                self.show(Levels::default());
                self.wake.notified().await;
                continue;
            }
            let next = Instant::now() + EVERY;
            let read = match self.endpoint() {
                Some(endpoint) => self.client.fetch_levels(&endpoint).await.ok(),
                None => None,
            };
            let lost = read.is_none();
            // Mất kết nối thì kim về 0, không đứng ở mức cũ.
            self.show(read.unwrap_or_default());
            match lost {
                true => sleep(WHEN_LOST).await,
                false => sleep_until(next).await,
            }
        }
    }

    fn show(&self, levels: Levels) {
        self.latest.send_if_modified(|current| {
            let changed = **current != levels;
            if changed {
                *current = Arc::new(levels);
            }
            changed
        });
    }
}
