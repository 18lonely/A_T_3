use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};

use ::thumbs::{Fetched, RemoteItem, Thumb, ThumbClient, Thumbs, valid_key};
use futures_util::{StreamExt, stream};
use serde::Serialize;
use tokio::{
    sync::{mpsc, watch},
    time::{Instant, sleep_until},
};
use ts_rs::TS;

use vmix::{Input, InputGroup, ListItem};

use crate::{Connection, ConnectionView, Phase, Snapshots, lengths::ItemLengths};

/// Số ảnh đọc cùng lúc. Ít, vì máy vMix còn bận việc quan trọng hơn.
const PARALLEL: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ThumbSource {
    /// Chưa nối vMix.
    #[default]
    Off,
    Searching,
    Ready,
    /// Không có máy chủ ảnh, app tự chụp qua vMix trên máy này.
    Snapshot,
    /// Đã nối vMix nhưng không có máy chủ ảnh.
    Missing,
    /// Ảnh lấy từ file mock.
    Mock,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct ThumbsView {
    pub source: ThumbSource,
    /// Số ảnh có từ vMix hoặc từ mock, không tính ảnh nằm trong file kế hoạch.
    pub count: usize,
    /// Mỗi ảnh có một số riêng, đổi khi ảnh đổi, để giao diện biết lúc nào tải lại.
    pub revisions: BTreeMap<String, u32>,
}

type Layer = BTreeMap<String, (Thumb, u32)>;

/// Mọi ảnh thu nhỏ, giữ trong RAM. Ảnh của nguồn đang dùng che ảnh trong file kế hoạch.
#[derive(Default)]
pub struct ThumbStore {
    inner: Mutex<Inner>,
    changed: watch::Sender<()>,
}

#[derive(Default)]
struct Inner {
    source: ThumbSource,
    live: Layer,
    mock: Option<Layer>,
    plan: Layer,
    last_revision: u32,
}

impl Inner {
    fn active(&self) -> &Layer {
        self.mock.as_ref().unwrap_or(&self.live)
    }

    fn layer(&mut self, thumbs: Thumbs) -> Layer {
        thumbs
            .into_iter()
            .map(|(key, thumb)| {
                self.last_revision += 1;
                (key, (thumb, self.last_revision))
            })
            .collect()
    }
}

impl ThumbStore {
    pub fn changes(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    pub fn get(&self, key: &str) -> Option<Thumb> {
        let inner = self.inner.lock().unwrap();
        let found = inner.active().get(key).or_else(|| inner.plan.get(key));
        found.map(|(thumb, _)| thumb.clone())
    }

    pub fn view(&self) -> ThumbsView {
        let inner = self.inner.lock().unwrap();
        let active = inner.active();
        ThumbsView {
            source: match inner.mock {
                Some(_) => ThumbSource::Mock,
                None => inner.source,
            },
            count: active.len(),
            revisions: inner
                .plan
                .iter()
                .chain(active)
                .map(|(key, (_, revision))| (key.clone(), *revision))
                .collect(),
        }
    }

    /// Ảnh của nguồn đang dùng, để lưu vào mock.
    pub fn active(&self) -> Thumbs {
        let inner = self.inner.lock().unwrap();
        let layer = inner.active().iter();
        layer
            .map(|(k, (thumb, _))| (k.clone(), thumb.clone()))
            .collect()
    }

    pub fn collect<'a>(&self, keys: impl Iterator<Item = &'a str>) -> Thumbs {
        let keys: HashSet<&str> = keys.collect();
        keys.into_iter()
            .filter_map(|key| Some((key.to_owned(), self.get(key)?)))
            .collect()
    }

    /// `None` là ra khỏi Mock Mode.
    pub fn set_mock(&self, thumbs: Option<Thumbs>) {
        self.edit(|inner| inner.mock = thumbs.map(|t| inner.layer(t)));
    }

    pub fn set_plan(&self, thumbs: Thumbs) {
        self.edit(|inner| inner.plan = inner.layer(thumbs));
    }

    pub fn add_plan(&self, thumbs: Thumbs) {
        self.edit(|inner| {
            for (key, thumb) in thumbs {
                put(&mut inner.last_revision, &mut inner.plan, key, thumb);
            }
        });
    }

    /// App đang tự chụp ảnh, tức là không có máy chủ ảnh.
    pub(crate) fn snapping(&self) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.mock.is_none() && inner.source == ThumbSource::Snapshot
    }

    pub(crate) fn put_live(&self, key: String, thumb: Thumb) {
        self.edit(|inner| put(&mut inner.last_revision, &mut inner.live, key, thumb));
    }

    fn keep_live(&self, keys: &HashSet<String>) {
        if self
            .inner
            .lock()
            .unwrap()
            .live
            .keys()
            .any(|k| !keys.contains(k))
        {
            self.edit(|inner| inner.live.retain(|key, _| keys.contains(key)));
        }
    }

    fn clear_live(&self, source: ThumbSource) {
        self.edit(|inner| {
            inner.live.clear();
            inner.source = source;
        });
    }

    fn set_source(&self, source: ThumbSource) {
        if self.inner.lock().unwrap().source != source {
            self.edit(|inner| inner.source = source);
        }
    }

    fn edit(&self, change: impl FnOnce(&mut Inner)) {
        change(&mut self.inner.lock().unwrap());
        self.changed.send_replace(());
    }
}

/// Ảnh không đổi thì giữ số cũ, để giao diện khỏi tải lại.
fn put(last_revision: &mut u32, layer: &mut Layer, key: String, thumb: Thumb) {
    if layer.get(&key).is_none_or(|(old, _)| *old != thumb) {
        *last_revision += 1;
        layer.insert(key, (thumb, *last_revision));
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ThumbTiming {
    pub timeout: Duration,
    /// Chu kỳ hỏi lại toàn bộ ảnh.
    pub refresh: Duration,
    /// Chờ giữa các lần tìm khi không có máy chủ ảnh.
    pub retry: Duration,
    /// Nghỉ giữa hai lần tự chụp, để vMix không bị dồn việc.
    pub gap: Duration,
}

impl Default for ThumbTiming {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(5),
            refresh: Duration::from_secs(60),
            retry: Duration::from_secs(30),
            gap: Duration::from_millis(100),
        }
    }
}

/// Tác vụ đọc ảnh cho các input của vMix đang nối. Ở Mock Mode thì không đọc gì (BR-25).
pub struct ThumbReader {
    requests: mpsc::UnboundedSender<Request>,
}

enum Request {
    /// Đọc lại một ảnh, hoặc mọi ảnh.
    Refresh(Option<String>),
    /// Đổi cổng máy chủ ảnh và chu kỳ làm mới, rồi tìm lại từ đầu.
    Configure { port: u16, refresh: Duration },
}

impl ThumbReader {
    /// Phải gọi bên trong một runtime Tokio.
    pub fn spawn(
        store: Arc<ThumbStore>,
        connection: &Connection,
        port: u16,
        snapshots: Option<Arc<Snapshots>>,
        timing: ThumbTiming,
    ) -> Self {
        let (requests, inbox) = mpsc::unbounded_channel();
        let worker = Worker {
            client: ThumbClient::new(timing.timeout),
            store,
            view: connection.view(),
            lengths: connection.lengths(),
            port,
            snapshots,
            snapping: false,
            queue: VecDeque::new(),
            timing,
            host: String::new(),
            seen: HashMap::new(),
            due: Instant::now(),
        };
        tokio::spawn(worker.run(inbox));
        Self { requests }
    }

    /// Đọc lại một ảnh, hoặc mọi ảnh nếu `key` trống (FR-25).
    pub fn refresh(&self, key: Option<String>) {
        let _ = self.requests.send(Request::Refresh(key));
    }

    pub fn configure(&self, port: u16, refresh: Duration) {
        let _ = self.requests.send(Request::Configure { port, refresh });
    }
}

struct Worker {
    client: ThumbClient,
    store: Arc<ThumbStore>,
    view: watch::Receiver<Arc<ConnectionView>>,
    lengths: Arc<ItemLengths>,
    port: u16,
    snapshots: Option<Arc<Snapshots>>,
    /// Đang tự chụp vì không có máy chủ ảnh.
    snapping: bool,
    /// Các input chờ tự chụp. Mỗi bước chụp một ảnh, nên yêu cầu mới không phải chờ cả loạt.
    queue: VecDeque<String>,
    timing: ThumbTiming,
    host: String,
    /// Các khóa đã hỏi, kèm `Last-Modified` nếu có ảnh.
    seen: HashMap<String, Option<String>>,
    /// Lúc hỏi lại toàn bộ.
    due: Instant,
}

/// Nơi lấy một ảnh: input, hoặc mục thứ `item` của Video List, tính từ 1.
#[derive(Clone)]
struct Target {
    input: String,
    item: Option<usize>,
}

/// Ghép danh sách của máy chủ ảnh với danh sách của vMix. Hai bên lệch nhau, ví dụ máy chủ
/// chưa kịp cập nhật, thì bỏ qua mục đó chứ không gán nhầm.
fn match_items(ours: &[ListItem], theirs: &[RemoteItem]) -> Vec<(String, u64)> {
    if ours.len() != theirs.len() {
        return Vec::new();
    }
    let pairs = ours.iter().zip(theirs);
    let same = pairs.filter(|(a, b)| b.name.is_empty() || a.name.eq_ignore_ascii_case(&b.name));
    same.filter_map(|(a, b)| Some((a.key.clone(), b.duration_ms?)))
        .collect()
}

impl Worker {
    async fn run(mut self, mut inbox: mpsc::UnboundedReceiver<Request>) {
        loop {
            let reading = self.step().await;
            let next_snap = Instant::now() + self.timing.gap;
            tokio::select! {
                changed = self.view.changed() => if changed.is_err() { return },
                () = sleep_until(self.due), if reading => {}
                () = sleep_until(next_snap), if reading && !self.queue.is_empty() => {}
                request = inbox.recv() => match request {
                    None => return,
                    Some(Request::Refresh(None)) => {
                        self.seen.clear();
                        self.due = Instant::now();
                    }
                    Some(Request::Refresh(Some(key))) => {
                        self.seen.remove(&key);
                    }
                    Some(Request::Configure { port, refresh }) => {
                        self.port = port;
                        self.timing.refresh = refresh;
                        self.seen.clear();
                        self.due = Instant::now();
                        self.snapping = false;
                    }
                },
            }
        }
    }

    /// Trả về `true` nếu đang nối vMix, tức là còn phải hỏi lại theo chu kỳ.
    async fn step(&mut self) -> bool {
        let view = self.view.borrow_and_update().clone();
        let state = match (view.phase, &view.vmix) {
            (Phase::Connected, Some(state)) => state,
            // Mất kết nối tạm thời thì vẫn giữ ảnh cũ để xem.
            (Phase::Retrying, Some(_)) => return false,
            _ => {
                if !self.host.is_empty() {
                    self.host.clear();
                    self.queue.clear();
                    self.snapping = false;
                    self.store.clear_live(ThumbSource::Off);
                }
                return false;
            }
        };
        if self.host != view.host {
            self.host.clone_from(&view.host);
            self.seen.clear();
            self.queue.clear();
            self.snapping = false;
            self.due = Instant::now();
            self.store.clear_live(ThumbSource::Searching);
        }
        let mut targets: HashMap<String, Target> = HashMap::new();
        for input in state.inputs.iter().filter(|i| valid_key(&i.key)) {
            let target = |item| Target {
                input: input.key.clone(),
                item,
            };
            targets.insert(input.key.clone(), target(None));
            for (index, item) in input.items.iter().enumerate() {
                targets.insert(item.key.clone(), target(Some(index + 1)));
            }
        }
        let keys = targets.keys().cloned().collect();
        self.store.keep_live(&keys);
        self.seen.retain(|key, _| keys.contains(key));

        let all = Instant::now() >= self.due;
        targets.retain(|key, _| all || !self.seen.contains_key(key));
        if !targets.is_empty() {
            let wanted: Vec<String> = targets.keys().cloned().collect();
            // Đang tự chụp thì chỉ tìm lại máy chủ ảnh ở mỗi lần làm mới toàn bộ, vì tìm mất vài giây.
            let found = (all || !self.snapping) && self.read(targets).await;
            if found {
                self.read_lists(&state.inputs, &wanted).await;
            }
            self.snapping = !found && self.snapshots.as_ref().is_some_and(|s| s.available());
            self.store.set_source(match (found, self.snapping) {
                (true, _) => ThumbSource::Ready,
                (_, true) => ThumbSource::Snapshot,
                _ => ThumbSource::Missing,
            });
            if self.snapping {
                self.enqueue(&state.inputs, &wanted);
            } else {
                self.queue.clear();
                if !found {
                    self.due = Instant::now() + self.timing.retry;
                }
            }
        }
        if let (Some(snapshots), Some(key)) = (&self.snapshots, self.queue.pop_front())
            && let Some(thumb) = snapshots.take(&key, &key).await
        {
            self.store.put_live(key, thumb);
        }
        if Instant::now() >= self.due {
            self.due = Instant::now() + self.timing.refresh;
        }
        true
    }

    /// Xếp hàng chờ chụp theo thứ tự input. Vừa hỏi riêng một ảnh thì ảnh đó được chụp trước.
    fn enqueue(&mut self, inputs: &[vmix::Input], wanted: &[String]) {
        self.seen
            .extend(wanted.iter().map(|key| (key.clone(), None)));
        self.queue.retain(|key| !wanted.contains(key));
        let keys = inputs
            .iter()
            .filter(|i| i.group != InputGroup::Audio && wanted.contains(&i.key))
            .map(|i| i.key.clone());
        for key in keys {
            match wanted {
                [_] => self.queue.push_front(key),
                _ => self.queue.push_back(key),
            }
        }
    }

    /// Vẫn đang nối đúng máy này. Vừa ngắt hoặc vừa vào Mock Mode thì không gửi thêm yêu cầu nào.
    fn live(&self) -> bool {
        let now = self.view.borrow();
        now.phase == Phase::Connected && now.host == self.host
    }

    /// Thời lượng từng mục theo máy chủ ảnh. Chỉ là đọc, nên đọc cả khi đang phát (BR-32).
    async fn read_lists(&self, inputs: &[Input], wanted: &[String]) {
        for input in inputs {
            let asked = |item: &ListItem| wanted.contains(&item.key);
            if !input.items.iter().any(asked) || !self.live() {
                continue;
            }
            let items = self.client.items(&self.host, self.port, &input.key).await;
            if let Some(items) = items {
                self.lengths.learn(match_items(&input.items, &items));
            }
        }
    }

    /// Trả về `false` nếu không có máy chủ ảnh.
    async fn read(&mut self, targets: HashMap<String, Target>) -> bool {
        // Đánh dấu trước, để khi không có máy chủ thì chờ tới chu kỳ sau chứ không hỏi dồn.
        let jobs: Vec<_> = targets
            .into_iter()
            .map(|(key, target)| {
                let stamp = self.seen.entry(key.clone()).or_default().clone();
                (key, target, stamp)
            })
            .collect();
        let this = &*self;
        let results = stream::iter(jobs)
            .map(|(key, Target { input, item }, stamp)| async move {
                let (host, port) = (&this.host, this.port);
                let result = match this.live() {
                    true => {
                        let stamp = stamp.as_deref();
                        this.client.fetch(host, port, &input, item, stamp).await
                    }
                    false => Fetched::Missing,
                };
                (key, result)
            })
            .buffer_unordered(PARALLEL);
        let mut results = Box::pin(results);
        let mut stamps = Vec::new();
        let mut found = true;
        while let Some((key, result)) = results.next().await {
            match result {
                Fetched::Image { thumb, stamp } => {
                    stamps.push((key.clone(), stamp));
                    self.store.put_live(key, thumb);
                }
                // Máy chủ đang chụp lại thì tạm thời không có ảnh. Giữ ảnh cũ.
                Fetched::Same | Fetched::Missing => {}
                Fetched::Unreachable => {
                    found = false;
                    break;
                }
            }
        }
        drop(results);
        self.seen.extend(stamps);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_lists_that_do_not_match_are_ignored() {
        let ours = ["D:\\a.mp4", "D:\\b.mp4"].map(|path| ListItem::new("k", path, true));
        let theirs = |names: &[&str]| -> Vec<_> {
            let items = names.iter().map(|name| RemoteItem {
                name: name.to_string(),
                duration_ms: Some(5000),
            });
            items.collect()
        };
        let matched = |names: &[&str]| -> Vec<_> {
            let found = match_items(&ours, &theirs(names)).into_iter();
            found.map(|(key, _)| key).collect()
        };
        assert_eq!(matched(&["A.mp4", ""]), [&*ours[0].key, &ours[1].key]);
        assert_eq!(matched(&["khác.mp4", "b.mp4"]), [&*ours[1].key]);
        assert!(matched(&["a.mp4"]).is_empty());
    }
}
