//! Nhật ký phát: input nào lên sóng, từ lúc nào đến lúc nào (FR-81).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vmix::Input;

use super::Entry;
use crate::{ConnectionView, Phase};

/// Vị trí trên hình: 0 là Program, 1 đến 8 là kênh overlay.
const PROGRAM: u8 = 0;
/// Fade to Black che cả Program lẫn overlay, nên có dòng riêng để đối soát.
const FADE_TO_BLACK: u8 = 9;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AirInput {
    pub key: String,
    pub number: u32,
    pub title: String,
    /// Mục đang chạy, khi input là Video List.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[ts(as = "Option<String>", optional)]
    pub item: String,
}

impl AirInput {
    fn new(input: &Input) -> Self {
        let item = input.selected.and_then(|n| input.item(n));
        Self {
            key: input.key.clone(),
            number: input.number,
            title: input.title.clone(),
            item: item.map(|i| i.name.clone()).unwrap_or_default(),
        }
    }

    /// vMix đánh số lại hay đổi tên input thì vẫn là một lần lên sóng.
    fn same(&self, other: &Self) -> bool {
        self.key == other.key && self.item == other.item
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AirEnd {
    Ended,
    /// Vẫn đang lên sóng.
    OnAir,
    /// Còn lên sóng khi sang ngày mới, xem tiếp ở ngày sau.
    NextDay,
    /// Mất kết nối hoặc tắt app, nên không biết lúc kết thúc thật.
    Lost,
}

/// Một lần lên sóng.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct AirRow {
    pub slot: u8,
    pub number: u32,
    pub title: String,
    pub item: String,
    pub from: String,
    /// Với [`AirEnd::Lost`] thì đây là lúc cuối cùng còn theo dõi được.
    pub to: Option<String>,
    #[ts(type = "number | null")]
    pub ms: Option<u64>,
    pub end: AirEnd,
}

/// So mỗi lần đọc vMix với lần trước để biết thứ gì vừa lên hoặc xuống.
#[derive(Default)]
pub(crate) struct OnAir(BTreeMap<u8, AirInput>);

impl OnAir {
    pub fn follow(&mut self, view: &ConnectionView) -> Vec<Entry> {
        let vmix = view
            .vmix
            .as_ref()
            .filter(|_| view.phase == Phase::Connected);
        let Some(vmix) = vmix else {
            return self.leave();
        };
        let mut now = BTreeMap::new();
        for input in &vmix.inputs {
            if vmix.program == Some(input.number) {
                now.insert(PROGRAM, AirInput::new(input));
            }
            for channel in &input.overlays {
                now.insert(*channel, AirInput::new(input));
            }
        }
        if vmix.fade_to_black {
            now.insert(FADE_TO_BLACK, AirInput::default());
        }
        let mut entries = Vec::new();
        for slot in PROGRAM..=FADE_TO_BLACK {
            let input = now.get(&slot);
            let unchanged = match (self.0.get(&slot), input) {
                (Some(old), Some(new)) => old.same(new),
                (None, None) => true,
                _ => false,
            };
            if !unchanged {
                entries.push(air(slot, input.cloned(), false));
            }
        }
        self.0 = now;
        entries
    }

    /// Không theo dõi được nữa.
    pub fn leave(&mut self) -> Vec<Entry> {
        let slots = std::mem::take(&mut self.0).into_keys();
        slots.map(|slot| air(slot, None, true)).collect()
    }
}

fn air(slot: u8, input: Option<AirInput>, lost: bool) -> Entry {
    Entry::Air {
        slot,
        input,
        since: None,
        lost,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(program: u32, overlay: &str, black: &str, item: u32) -> ConnectionView {
        let xml = format!(
            "<vmix><inputs><input key=\"a\" number=\"1\" type=\"Capture\" title=\"Cam 1\"/>\
             <input key=\"b\" number=\"2\" type=\"VideoList\" title=\"QC\" selectedIndex=\"{item}\">\
             <list><item>x.mp4</item><item>y.mp4</item></list></input></inputs>\
             <overlays><overlay number=\"3\">{overlay}</overlay></overlays>\
             <active>{program}</active><fadeToBlack>{black}</fadeToBlack></vmix>"
        );
        ConnectionView {
            phase: Phase::Connected,
            vmix: Some(vmix::parse_state(&xml).unwrap()),
            ..Default::default()
        }
    }

    fn follow(on_air: &mut OnAir, view: &ConnectionView) -> Vec<String> {
        let entries = on_air.follow(view).into_iter();
        entries
            .map(|entry| match entry {
                Entry::Air {
                    slot, input, lost, ..
                } => {
                    let name = input.map(|i| format!("{} {}", i.title, i.item));
                    let name = name.unwrap_or(if lost { "mất" } else { "xuống" }.into());
                    format!("{slot} {name}").trim_end().to_owned()
                }
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn reports_only_what_changes() {
        let mut on_air = OnAir::default();
        let first = view(1, "", "False", 1);
        assert_eq!(follow(&mut on_air, &first), ["0 Cam 1"]);
        assert!(follow(&mut on_air, &first).is_empty());
        let list = view(2, "1", "False", 1);
        assert_eq!(follow(&mut on_air, &list), ["0 QC x.mp4", "3 Cam 1"]);
        // Video List sang mục kế là một lần lên sóng mới, để đối soát quảng cáo.
        let next = view(2, "", "True", 2);
        assert_eq!(follow(&mut on_air, &next), ["0 QC y.mp4", "3 xuống", "9"]);
        let lost = ConnectionView {
            phase: Phase::Retrying,
            ..next
        };
        assert_eq!(follow(&mut on_air, &lost), ["0 mất", "9 mất"]);
        assert!(follow(&mut on_air, &lost).is_empty());
    }
}
