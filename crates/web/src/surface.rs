//! Bố cục nút gửi cho máy tính bảng: phần của kế hoạch cần để bấm. Không có ghi chú, liên hệ
//! hay thông tin chương trình, vì những phần đó không dùng để điều khiển.

use std::{collections::BTreeMap, sync::Arc};

use domain::{AfterCue, CueColor, CueItem, ItemBody, MixerSetup, Plan, ReplaySetup, ShowOverlays};
use serde::Serialize;
use ts_rs::TS;

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SurfaceCue {
    pub id: String,
    pub name: String,
    /// Giây.
    pub length: u32,
    pub color: Option<CueColor>,
    pub after: AfterCue,
    /// Các lệnh bấm được. Mã của lệnh là `buttonId` của `/api/fire`.
    pub items: Vec<CueItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Surface {
    /// `None` khi app chưa mở kế hoạch.
    pub name: Option<String>,
    pub cues: Vec<SurfaceCue>,
    pub overlays: ShowOverlays,
    pub category_labels: BTreeMap<String, String>,
    pub mixer: MixerSetup,
    pub replay: ReplaySetup,
}

impl Surface {
    pub fn new(plan: Option<&Arc<Plan>>) -> Self {
        let Some(plan) = plan else {
            return Self::default();
        };
        let cues = plan.cues.iter().map(|cue| SurfaceCue {
            id: cue.id.clone(),
            name: cue.name.clone(),
            length: cue.length,
            color: cue.color,
            after: cue.after,
            items: cue
                .items
                .iter()
                .filter(|i| pressable(i))
                .map(public)
                .collect(),
        });
        Self {
            name: Some(plan.name.clone()),
            cues: cues.collect(),
            overlays: plan.overlays.clone(),
            category_labels: plan.category_labels.clone(),
            mixer: plan.mixer.clone(),
            replay: plan.replay.clone(),
        }
    }
}

fn pressable(item: &CueItem) -> bool {
    !matches!(item.body, ItemBody::Text | ItemBody::LineBreak)
}

/// HTTP Request có thể mang mật khẩu của thiết bị khác trong địa chỉ hoặc nội dung. Máy tính bảng
/// chỉ cần tên nút.
fn public(item: &CueItem) -> CueItem {
    let mut item = item.clone();
    item.kept.clear();
    if let ItemBody::Http { url, body, .. } = &mut item.body {
        if item.label.is_empty() {
            let host = url.split("://").nth(1).unwrap_or(url);
            let host = host.split(['/', '?']).next().unwrap_or_default();
            item.label = host.rsplit('@').next().unwrap_or_default().to_owned();
        }
        url.clear();
        body.clear();
    }
    item
}

/// Số phiên bản của bố cục, đổi khi nội dung đổi.
pub fn version(json: &str) -> String {
    let hash = json.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{Contact, Cue, HttpMethod};

    #[test]
    fn leaves_private_parts_out() {
        let mut plan = Plan::new("Đêm nhạc");
        plan.info.contacts = vec![Contact {
            name: "Số riêng".into(),
            ..Default::default()
        }];
        let web = ItemBody::Http {
            method: HttpMethod::Post,
            url: "http://admin:matkhau@10.0.0.9/den?key=bimat".into(),
            content_type: "text/plain".into(),
            body: "bimat".into(),
        };
        plan.cues.push(Arc::new(Cue {
            name: "Mở màn".into(),
            notes: "ghi chú nội bộ".into(),
            items: vec![
                CueItem::new("Nhắc MC", ItemBody::Text),
                CueItem::new("", ItemBody::vmix("Cut", None)),
                CueItem::new("", web),
            ],
            ..Default::default()
        }));
        let surface = Surface::new(Some(&Arc::new(plan)));
        let json = serde_json::to_string(&surface).unwrap();
        for secret in ["matkhau", "bimat", "admin", "Số riêng", "nội bộ", "Nhắc MC"] {
            assert!(!json.contains(secret), "{secret}: {json}");
        }
        assert_eq!(surface.cues[0].items.len(), 2);
        assert_eq!(surface.cues[0].items[1].label, "10.0.0.9");
        assert_ne!(version(&json), version("{}"));
        assert_eq!(Surface::new(None).name, None);
    }
}
