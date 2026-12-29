//! Overlay hai cấp (BR-23, BR-24) và nhãn danh mục vMix.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Cue, InputRef, Plan};

/// vMix có 8 kênh overlay, đánh số từ 1.
pub const OVERLAY_CHANNELS: usize = 8;
const MAX_CATEGORY_LABEL: usize = 30;

/// Overlay chương trình: dùng chung cho cả show, ví dụ logo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ShowOverlays {
    /// App tự bật tắt overlay theo cue. Tắt đi thì app không đụng tới overlay nào.
    pub auto: bool,
    pub channels: Vec<ShowOverlay>,
}

impl Default for ShowOverlays {
    fn default() -> Self {
        Self {
            auto: true,
            channels: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ShowOverlay {
    pub channel: u8,
    pub input: InputRef,
    /// Tự bật khi phát. Tắt đi thì kênh chỉ là input gán sẵn, để cue dùng hoặc bật bằng tay.
    pub active: bool,
    #[serde(default)]
    pub mode: OverlayMode,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum OverlayMode {
    /// Luôn bật khi phát.
    #[default]
    Always,
    /// Nhường kênh khi cue có overlay riêng ở kênh này.
    YieldToCue,
}

/// Overlay chỉ bật trong lúc cue chạy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CueOverlay {
    pub channel: u8,
    /// `None` là dùng input đã gán cho kênh ở overlay chương trình.
    #[serde(default)]
    pub input: Option<InputRef>,
}

impl InputRef {
    /// Cùng một input trong vMix. Tên và số có thể đã đổi, chỉ khóa là cố định.
    pub fn same(&self, other: &InputRef) -> bool {
        match (self.key.as_str(), other.key.as_str()) {
            ("", "") => self.number == other.number,
            (a, b) => a == b,
        }
    }
}

impl ShowOverlays {
    pub fn get(&self, channel: u8) -> Option<&ShowOverlay> {
        self.channels.iter().find(|o| o.channel == channel)
    }
}

impl Plan {
    /// Input phải hiện ở một kênh khi `cue` đang chạy, `None` nếu kênh phải tắt.
    ///
    /// Kênh để Luôn bật thì giữ nguyên cả khi cue muốn mượn. Giao diện báo trước việc này.
    pub fn overlay_during<'a>(&'a self, cue: &'a Cue, channel: u8) -> Option<&'a InputRef> {
        let show = self.overlays.get(channel);
        let own = show.filter(|o| o.active).map(|o| &o.input);
        let borrowed = cue
            .overlays
            .iter()
            .find(|o| o.channel == channel)
            .and_then(|o| o.input.as_ref().or(show.map(|o| &o.input)));
        match show {
            Some(show) if show.active && show.mode == OverlayMode::Always => own,
            _ => borrowed.or(own),
        }
    }
}

/// Bỏ kênh không có thật và kênh lặp lại, xếp theo số kênh.
pub(crate) fn tidy<T>(mut list: Vec<T>, channel: impl Fn(&T) -> u8) -> Vec<T> {
    list.retain(|o| (1..=OVERLAY_CHANNELS as u8).contains(&channel(o)));
    list.sort_by_key(|o| channel(o));
    list.dedup_by_key(|o| channel(o));
    list
}

/// Mã danh mục đúng như vMix nhận: `All`, sáu màu, và `Custom1` đến `Custom16`.
/// Trả về cách viết chuẩn, `None` nếu không phải danh mục.
pub fn category_id(name: &str) -> Option<String> {
    const FIXED: [&str; 7] = ["All", "Red", "Green", "Orange", "Purple", "Aqua", "Blue"];
    let fixed = FIXED.iter().find(|id| id.eq_ignore_ascii_case(name));
    fixed.map(|id| (*id).to_owned()).or_else(|| {
        let number = name.to_ascii_lowercase();
        let number: u8 = number.strip_prefix("custom")?.parse().ok()?;
        (1..=16)
            .contains(&number)
            .then(|| format!("Custom{number}"))
    })
}

/// Nhãn trống nghĩa là không đặt nhãn.
pub(crate) fn tidy_labels(labels: BTreeMap<String, String>) -> BTreeMap<String, String> {
    labels
        .into_iter()
        .filter_map(|(id, label)| {
            let label: String = label.trim().chars().take(MAX_CATEGORY_LABEL).collect();
            Some((category_id(&id)?, label)).filter(|(_, label)| !label.is_empty())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PlanEdit;

    fn input(key: &str) -> InputRef {
        InputRef {
            key: key.into(),
            ..Default::default()
        }
    }

    #[test]
    fn show_and_cue_share_a_channel() {
        let mut plan = Plan::new("Thử");
        plan.overlays.channels = vec![ShowOverlay {
            channel: 1,
            input: input("logo"),
            active: true,
            mode: OverlayMode::YieldToCue,
        }];
        let plain = Cue::default();
        let borrowing = |input| Cue {
            overlays: vec![CueOverlay { channel: 1, input }],
            ..Default::default()
        };
        let on = |plan: &Plan, cue: &Cue, channel| {
            plan.overlay_during(cue, channel).map(|i| i.key.clone())
        };
        let name = borrowing(Some(input("tên")));
        assert_eq!(on(&plan, &plain, 1).as_deref(), Some("logo"));
        assert_eq!(on(&plan, &name, 1).as_deref(), Some("tên"), "nhường");
        assert_eq!(on(&plan, &borrowing(None), 1).as_deref(), Some("logo"));
        assert_eq!(on(&plan, &name, 2), None);

        plan.overlays.channels[0].mode = OverlayMode::Always;
        assert_eq!(on(&plan, &name, 1).as_deref(), Some("logo"), "luôn bật");

        // Kênh chỉ gán sẵn input thì cue vẫn mượn được input đó (BR-24).
        plan.overlays.channels[0].active = false;
        assert_eq!(on(&plan, &plain, 1), None);
        assert_eq!(on(&plan, &borrowing(None), 1).as_deref(), Some("logo"));
        assert_eq!(on(&plan, &name, 1).as_deref(), Some("tên"));
    }

    #[test]
    fn edits_drop_what_vmix_does_not_have() {
        let plan = Plan::new("Thử");
        let overlay = |channel| ShowOverlay {
            channel,
            input: input("x"),
            active: true,
            mode: OverlayMode::Always,
        };
        let overlays = ShowOverlays {
            auto: true,
            channels: [9, 3, 0, 1, 3].map(overlay).into(),
        };
        let plan = plan.apply(PlanEdit::SetOverlays { overlays }).unwrap();
        let channels: Vec<_> = plan.overlays.channels.iter().map(|o| o.channel).collect();
        assert_eq!(channels, [1, 3]);

        let labels = [
            ("custom2", " Khách mời "),
            ("Red", ""),
            ("Custom17", "x"),
            ("1", "x"),
        ];
        let labels = labels.map(|(id, l)| (id.to_owned(), l.to_owned())).into();
        let plan = plan.apply(PlanEdit::SetCategoryLabels { labels }).unwrap();
        let labels: Vec<_> = plan.category_labels.into_iter().collect();
        assert_eq!(labels, [("Custom2".to_owned(), "Khách mời".to_owned())]);
    }

    #[test]
    fn older_files_get_the_defaults() {
        let plan: Plan = serde_json::from_str(r#"{"name":"Cũ","cues":[{"id":"a"}]}"#).unwrap();
        assert!(plan.overlays.auto);
        assert!(plan.cues[0].overlays.is_empty());
    }
}
