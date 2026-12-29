//! SSE: đẩy trạng thái tới từng máy ngay khi có thay đổi.
//!
//! Mỗi máy một tác vụ. Máy nào mạng chậm thì tác vụ của máy đó phải chờ, và khi gửi được thì
//! chỉ gửi trạng thái mới nhất, nên không làm chậm máy khác và không dồn ứ.

use std::{convert::Infallible, sync::Arc, time::Duration};

use app_core::{
    ConnectionView, LevelWatch, Levels, MixerView, PlaybackView, PtzView, ScoreView, ThumbsView,
    TickerView, TitlesView,
};
use axum::response::sse::Event;
use futures_util::Stream;
use serde::Serialize;
use tokio::{
    sync::{mpsc, watch},
    time::{MissedTickBehavior, interval, sleep},
};
use ts_rs::TS;
use vmix::Input;

use crate::{Hub, PlanStatus, Surface, surface};

/// Gửi lại trạng thái phát mỗi giây. Một gói tới trễ chỉ làm đồng hồ lệch tới nhịp kế, và máy
/// tính bảng biết ngay khi mất kết nối vì không còn thấy nhịp này (FR-31).
const BEAT: Duration = Duration::from_secs(1);
/// vMix đổi dồn dập, ví dụ khi kéo fader, thì gộp lại.
const GROUP: Duration = Duration::from_millis(50);

/// Một loại tin. Tên trên đường truyền là tên trường `type`.
#[derive(Clone, Debug, Serialize, TS)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
#[ts(export)]
pub enum WebEvent {
    /// Bố cục nút, kèm số phiên bản.
    Surface {
        version: String,
        surface: Surface,
    },
    /// Trạng thái phát như app đang hiện.
    Playback(PlaybackView),
    /// Trạng thái phát viết gọn, giống `/api/plan`.
    Plan(PlanStatus),
    Vmix(VmixPatch),
    Mixer(MixerView),
    Ptz(PtzView),
    Score(Box<ScoreView>),
    /// Các title nhận tỷ số, và các title có thể chọn.
    Titles(TitlesView),
    Ticker(TickerView),
    Thumbs(ThumbsView),
    Levels(Levels),
}

/// Trạng thái vMix. Show có cả trăm input, nên sau lần đầu chỉ gửi input nào vừa đổi.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct VmixPatch {
    /// `vmix.inputs` luôn rỗng, lấy danh sách ở hai trường dưới.
    pub view: ConnectionView,
    /// Cả danh sách. `None` là giữ danh sách cũ và chỉ áp `changed`.
    pub inputs: Option<Vec<Input>>,
    pub changed: Vec<Input>,
}

impl VmixPatch {
    fn new(before: Option<&ConnectionView>, now: &ConnectionView) -> Self {
        let mut view = now.clone();
        let inputs = view.vmix.as_mut().map(|v| std::mem::take(&mut v.inputs));
        let inputs = inputs.unwrap_or_default();
        let old = before.and_then(|b| b.vmix.as_ref()).map(|v| &v.inputs);
        let same_list = old.filter(|old| {
            let keys = |list: &[Input]| {
                list.iter()
                    .map(|i| (i.number, i.key.clone()))
                    .collect::<Vec<_>>()
            };
            keys(old) == keys(&inputs)
        });
        match same_list {
            Some(old) => {
                let pairs = inputs.into_iter().zip(old);
                let changed = pairs.filter(|(new, old)| new != *old);
                Self {
                    view,
                    inputs: None,
                    changed: changed.map(|(new, _)| new).collect(),
                }
            }
            None => Self {
                view,
                inputs: Some(inputs),
                changed: Vec::new(),
            },
        }
    }
}

/// Đếm một máy đang mở trang điều khiển.
struct Device(watch::Sender<usize>);

impl Device {
    fn new(count: watch::Sender<usize>) -> Self {
        count.send_modify(|n| *n += 1);
        Self(count)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.0.send_modify(|n| *n -= 1);
    }
}

type Outbox = mpsc::Sender<Result<Event, Infallible>>;

async fn send(outbox: &Outbox, event: WebEvent) -> Option<()> {
    let name = match event {
        WebEvent::Surface { .. } => "surface",
        WebEvent::Playback(_) => "playback",
        WebEvent::Plan(_) => "plan",
        WebEvent::Vmix(_) => "vmix",
        WebEvent::Mixer(_) => "mixer",
        WebEvent::Ptz(_) => "ptz",
        WebEvent::Score(_) => "score",
        WebEvent::Titles(_) => "titles",
        WebEvent::Ticker(_) => "ticker",
        WebEvent::Thumbs(_) => "thumbs",
        WebEvent::Levels(_) => "levels",
    };
    let event = Event::default().event(name).json_data(&event).ok()?;
    outbox.send(Ok(event)).await.ok()
}

pub fn stream(
    hub: Arc<Hub>,
    stop: watch::Receiver<bool>,
) -> impl Stream<Item = Result<Event, Infallible>> {
    let (outbox, inbox) = mpsc::channel(8);
    let device = Device::new(hub.devices.clone());
    run(outbox.clone(), stop, async move {
        let _device = device;
        feed(&hub, &outbox).await;
    });
    into_stream(inbox)
}

/// Đồng hồ mức đi riêng một luồng, chỉ mở khi trang cần tới đang hiện.
pub fn level_stream(
    mut watch: LevelWatch,
    stop: watch::Receiver<bool>,
) -> impl Stream<Item = Result<Event, Infallible>> {
    let (outbox, inbox) = mpsc::channel(2);
    run(outbox.clone(), stop, async move {
        loop {
            let levels = watch.latest.borrow_and_update().clone();
            if send(&outbox, WebEvent::Levels((*levels).clone()))
                .await
                .is_none()
            {
                return;
            }
            // Im lặng thì vẫn gửi một nhịp, để biết máy kia còn đó.
            let _ = tokio::time::timeout(BEAT, watch.latest.changed()).await;
        }
    });
    into_stream(inbox)
}

/// Chạy tới khi máy kia ngắt, hoặc máy chủ đóng.
fn run(
    outbox: Outbox,
    mut stop: watch::Receiver<bool>,
    feed: impl Future<Output = ()> + Send + 'static,
) {
    tokio::spawn(async move {
        tokio::select! {
            () = feed => {}
            () = outbox.closed() => {}
            _ = stop.wait_for(|stop| *stop) => {}
        }
    });
}

fn into_stream(
    inbox: mpsc::Receiver<Result<Event, Infallible>>,
) -> impl Stream<Item = Result<Event, Infallible>> {
    futures_util::stream::unfold(inbox, |mut inbox| async move {
        inbox.recv().await.map(|event| (event, inbox))
    })
}

/// Chỉ gửi khi có gì khác lần trước, vì trạng thái vMix đổi liên tục.
async fn send_titles(hub: &Hub, outbox: &Outbox, last: &mut Option<TitlesView>) -> Option<()> {
    let now = hub.score.titles();
    if last.as_ref() != Some(&now) {
        *last = Some(now.clone());
        send(outbox, WebEvent::Titles(now)).await?;
    }
    Some(())
}

async fn feed(hub: &Hub, outbox: &Outbox) -> Option<()> {
    let mut playing = hub.player.changes();
    let mut connection = hub.connection.clone();
    let mut mixer = hub.player.mixer_changes();
    let mut ptz = hub.ptz.changes();
    let mut score = hub.score.changes();
    let mut ticker = hub.score.ticker_changes();
    let mut titles: Option<TitlesView> = None;
    let mut thumbs = hub.thumbs.changes();
    let mut beat = interval(BEAT);
    beat.set_missed_tick_behavior(MissedTickBehavior::Delay);

    let mut plan = None;
    let mut version = String::new();
    let mut vmix: Option<Arc<ConnectionView>> = None;
    // Lần đầu gửi hết mọi thứ. Đánh dấu là mới, để vòng lặp dưới đây không phải lặp lại mã.
    connection.mark_changed();
    mixer.mark_changed();
    ptz.mark_changed();
    score.mark_changed();
    ticker.mark_changed();
    thumbs.mark_changed();
    let mut first = true;
    loop {
        let now = hub.player.plan();
        let moved = match (&plan, &now) {
            (Some(old), Some(new)) => !Arc::ptr_eq(old, new),
            (old, new) => old.is_some() != new.is_some(),
        };
        if first || moved {
            let surface = Surface::new(now.as_ref());
            plan = now;
            let json = serde_json::to_string(&surface).unwrap_or_default();
            let next = surface::version(&json);
            if next != version {
                version = next.clone();
                let event = WebEvent::Surface {
                    version: next,
                    surface,
                };
                send(outbox, event).await?;
            }
        }
        if std::mem::take(&mut first) {
            send(outbox, WebEvent::Playback(hub.player.view())).await?;
            send(outbox, WebEvent::Plan(PlanStatus::read(&hub.player))).await?;
        }
        tokio::select! {
            changed = connection.changed() => {
                changed.ok()?;
                let next = connection.borrow_and_update().clone();
                let patch = VmixPatch::new(vmix.as_deref(), &next);
                vmix = Some(next);
                send(outbox, WebEvent::Vmix(patch)).await?;
                send_titles(hub, outbox, &mut titles).await?;
                sleep(GROUP).await;
            }
            changed = playing.changed() => {
                changed.ok()?;
                // Tính lúc gửi, nên thời gian còn lại đúng tới lúc rời máy này.
                send(outbox, WebEvent::Playback(hub.player.view())).await?;
                send(outbox, WebEvent::Plan(PlanStatus::read(&hub.player))).await?;
            }
            changed = mixer.changed() => {
                changed.ok()?;
                let view = mixer.borrow_and_update().clone();
                send(outbox, WebEvent::Mixer(view)).await?;
            }
            changed = ptz.changed() => {
                changed.ok()?;
                let view = ptz.borrow_and_update().clone();
                send(outbox, WebEvent::Ptz((*view).clone())).await?;
            }
            changed = score.changed() => {
                changed.ok()?;
                // Đọc lúc gửi, nên đồng hồ đúng tới lúc rời máy này.
                send(outbox, WebEvent::Score(Box::new(hub.score.view()))).await?;
                send_titles(hub, outbox, &mut titles).await?;
            }
            changed = ticker.changed() => {
                changed.ok()?;
                send(outbox, WebEvent::Ticker(hub.score.ticker())).await?;
            }
            changed = thumbs.changed() => {
                changed.ok()?;
                send(outbox, WebEvent::Thumbs(hub.thumbs.view())).await?;
                // Lúc mới nối có cả trăm ảnh tới liền nhau.
                sleep(3 * GROUP).await;
            }
            _ = beat.tick() => send(outbox, WebEvent::Playback(hub.player.view())).await?,
        }
    }
}
