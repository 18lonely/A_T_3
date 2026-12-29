//! Quét thời lượng từng mục của Video List qua vMix (FR-13, BR-32).
//!
//! vMix chỉ cho biết thời lượng của mục đang chọn, nên phải chọn lần lượt từng mục rồi đọc lại.
//! Việc đó làm đổi hình của danh sách, vì thế chỉ được quét khi chương trình đang nghỉ và danh
//! sách không lên sóng. Lệnh gửi đi vẫn qua cùng hàng lệnh và cùng khóa với mọi lệnh khác.

use std::{
    ops::RangeInclusive,
    sync::{
        MutexGuard,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use domain::{CueItem, InputRef, ItemBody, Sound};
use serde::Serialize;
use tokio::time::{Instant, sleep};
use ts_rs::TS;
use vmix::Input;

use crate::{
    Outcome, Player, Sending, Snapshots, ThumbStore,
    commands::{Commands, same_input},
    journal::Source,
    player::Live,
};

/// Chờ vMix nạp xong một mục, quá thì coi như không đọc được thời lượng.
const ITEM_LIMIT: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(100);

/// Vì sao không quét được, hoặc dừng giữa chừng.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ScanError {
    /// Chương trình đang phát, hoặc vừa bắt đầu phát.
    Playing,
    /// Đang ở Mock Mode.
    Mock,
    Offline,
    /// vMix đang nối không được phép nhận lệnh.
    Locked,
    /// Danh sách đang có trên hình.
    OnAir,
    /// Đang quét một danh sách khác.
    Busy,
    /// Danh sách hoặc mục cần quét không còn trong vMix.
    NotFound,
    /// Người dùng dừng, hoặc vừa ra lệnh cho chính danh sách này.
    Stopped,
    /// vMix không nhận lệnh chọn mục.
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct ScanView {
    /// Khóa của Video List.
    pub key: String,
    /// Đã quét mấy mục trên tổng số.
    pub done: u32,
    pub total: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct ScanResult {
    /// Số mục đã đọc được thời lượng.
    pub read: u32,
    /// Số thứ tự các mục không có thời lượng, ví dụ file ảnh hoặc file đã mất.
    pub missing: Vec<u32>,
}

/// Một lượt quét đang chạy.
pub(crate) struct Scan {
    /// Mỗi lượt một mã, để lượt vừa bị dừng không chạy tiếp nhờ lượt mới.
    id: u32,
    input: InputRef,
    /// Mục đang chọn trước khi quét.
    selected: Option<u32>,
    done: u32,
    total: u32,
}

impl Scan {
    pub fn view(&self) -> ScanView {
        ScanView {
            key: self.input.key.clone(),
            done: self.done,
            total: self.total,
        }
    }

    /// Trả danh sách về mục cũ. Không gắn hạn giờ, vì để sai mục thì cue sau lên nhầm hình.
    pub fn restore(self, commands: &Commands) {
        if let Some(number) = self.selected {
            commands.push_state(select(&self.input, number), Source::App);
        }
    }
}

fn select(input: &InputRef, number: u32) -> CueItem {
    let mut body = ItemBody::vmix("SelectIndex", Some(input.clone()));
    if let ItemBody::Vmix { params, .. } = &mut body {
        params.insert("Value".into(), number.to_string());
    }
    CueItem {
        // Kết quả báo cho người bấm quét, không gắn vào nút lệnh nào.
        id: String::new(),
        ..CueItem::new("", body)
    }
}

impl Player {
    /// Quét các mục `items` (tính từ 1) của Video List `key`. Có `pictures` thì chụp luôn ảnh
    /// từng mục khi không có máy chủ ảnh.
    pub async fn scan_list(
        &self,
        key: &str,
        items: RangeInclusive<u32>,
        pictures: Option<(&Snapshots, &ThumbStore)>,
    ) -> Result<ScanResult, ScanError> {
        let (id, input) = self.start_scan(key, &items)?;
        self.0.changed.send_replace(());
        let mut result = ScanResult::default();
        let mut stopped = None;
        for number in items {
            match self.scan_item(id, &input, number, pictures).await {
                Ok(true) => result.read += 1,
                Ok(false) => result.missing.push(number),
                Err(error) => {
                    stopped = Some(error);
                    break;
                }
            }
            if let Some(scan) = self.0.live().scan.as_mut().filter(|s| s.id == id) {
                scan.done += 1;
            }
            self.0.changed.send_replace(());
        }
        let scan = self.0.live().scan.take_if(|scan| scan.id == id);
        // Danh sách vừa lên sóng thì để yên, đổi mục lúc này là đổi hình đang phát.
        if let Some(scan) = scan.filter(|_| stopped != Some(ScanError::OnAir)) {
            scan.restore(&self.0.commands);
        }
        self.0.changed.send_replace(());
        match stopped {
            Some(error) => Err(error),
            None => Ok(result),
        }
    }

    /// Dừng lượt quét đang chạy và trả danh sách về mục cũ.
    pub fn stop_scan(&self) {
        let scan = self.0.live().scan.take();
        if let Some(scan) = scan {
            scan.restore(&self.0.commands);
            self.0.changed.send_replace(());
        }
    }

    /// Người dùng sắp ra lệnh cho `input`. Nếu đó là danh sách đang quét thì dừng quét trước.
    /// Lệnh không ghi input tác động tới Preview hoặc Program, nên cũng tính.
    pub(crate) fn release_list(&self, input: Option<&InputRef>) {
        let touches = self.0.live().scan.as_ref().is_some_and(|scan| {
            input.is_none_or(|input| match input.key.as_str() {
                "" => input.number == scan.input.number,
                key => key == scan.input.key,
            })
        });
        if touches {
            self.stop_scan();
        }
    }

    fn start_scan(
        &self,
        key: &str,
        items: &RangeInclusive<u32>,
    ) -> Result<(u32, InputRef), ScanError> {
        self.0.gate.open().map_err(|reason| match reason {
            Sending::Mock => ScanError::Mock,
            Sending::Locked => ScanError::Locked,
            Sending::Offline | Sending::On => ScanError::Offline,
        })?;
        let wanted = InputRef {
            key: key.to_owned(),
            ..Default::default()
        };
        let input = self.0.gate.input(&wanted).ok_or(ScanError::NotFound)?;
        if input.item(*items.start()).is_none() || input.item(*items.end()).is_none() {
            return Err(ScanError::NotFound);
        }
        let mut live = self.0.live();
        if live.engine.playing() {
            return Err(ScanError::Playing);
        }
        if input.on_air() {
            return Err(ScanError::OnAir);
        }
        if live.scan.is_some() {
            return Err(ScanError::Busy);
        }
        static LAST: AtomicU32 = AtomicU32::new(0);
        let id = LAST.fetch_add(1, Ordering::Relaxed);
        let input_ref = InputRef {
            key: input.key,
            number: input.number,
            title: input.title,
            kind: input.kind,
        };
        live.scan = Some(Scan {
            id,
            input: input_ref.clone(),
            selected: input.selected,
            done: 0,
            total: items.end() - items.start() + 1,
        });
        Ok((id, input_ref))
    }

    /// Quét một mục. Trả về `false` nếu mục này không có thời lượng.
    async fn scan_item(
        &self,
        id: u32,
        input: &InputRef,
        number: u32,
        pictures: Option<(&Snapshots, &ThumbStore)>,
    ) -> Result<bool, ScanError> {
        let sent = {
            let live = self.still_scanning(id)?;
            let now = self.0.gate.input(input).ok_or(ScanError::NotFound)?;
            if now.on_air() {
                return Err(ScanError::OnAir);
            }
            // Vào hàng khi còn giữ khóa: nếu chương trình bắt đầu ngay sau đó thì lệnh trả về
            // mục cũ chắc chắn nằm sau lệnh này.
            let item = select(input, number);
            let sent = self.0.commands.ask(item, Sound::default(), Source::App);
            drop(live);
            sent
        };
        if sent.await.outcome != Outcome::Done {
            return Err(ScanError::Failed);
        }
        let Some((item, ms)) = self.read_selected(id, input, number).await? else {
            return Ok(false);
        };
        self.0.lengths.learn([(item.clone(), ms)]);
        if let Some((snapshots, store)) = pictures.filter(|(_, store)| store.snapping())
            && let Some(thumb) = snapshots.take(&input.key, &item).await
        {
            store.put_live(item, thumb);
        }
        Ok(true)
    }

    /// Khóa trạng thái phát, hoặc lý do lượt quét này phải dừng.
    fn still_scanning(&self, id: u32) -> Result<MutexGuard<'_, Live>, ScanError> {
        let live = self.0.live();
        match &live.scan {
            Some(scan) if scan.id == id => Ok(live),
            Some(_) => Err(ScanError::Stopped),
            None if live.engine.playing() => Err(ScanError::Playing),
            None => Err(ScanError::Stopped),
        }
    }

    /// Khóa và thời lượng của mục vừa chọn. Đợi hai lần đọc liền giống nhau, vì ngay sau khi đổi
    /// mục vMix có thể còn báo thời lượng cũ.
    async fn read_selected(
        &self,
        id: u32,
        input: &InputRef,
        number: u32,
    ) -> Result<Option<(String, u64)>, ScanError> {
        let started = Instant::now();
        let mut last = None;
        while started.elapsed() < ITEM_LIMIT {
            sleep(POLL).await;
            drop(self.still_scanning(id)?);
            let endpoint = self.0.gate.open().map_err(|_| ScanError::Offline)?;
            let Ok(state) = self.0.reader.fetch_state(&endpoint).await else {
                continue;
            };
            let mut inputs = state.inputs.iter();
            let Some(now) = inputs.find(|i| same_input(i, input)) else {
                return Err(ScanError::NotFound);
            };
            let read = selected_length(now, number);
            if read.is_some() && read == last {
                return Ok(read);
            }
            last = read;
        }
        Ok(None)
    }
}

fn selected_length(input: &Input, number: u32) -> Option<(String, u64)> {
    let chosen = input.selected == Some(number) && input.duration_ms > 0;
    let item = input.item(number).filter(|_| chosen)?;
    Some((item.key.clone(), input.duration_ms))
}
