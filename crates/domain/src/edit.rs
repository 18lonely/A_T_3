use std::{collections::BTreeMap, sync::Arc};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    AfterCue, Cue, CueItem, ItemBody, MixerSetup, Plan, ReplaySetup, ShowInfo, ShowOverlays,
    catalog, new_id, overlay,
};

/// Mọi thay đổi của người dùng lên kế hoạch. Mỗi thay đổi là một bước hoàn tác.
#[derive(Clone, Debug, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum PlanEdit {
    Rename {
        name: String,
    },
    /// Tên và thông tin chương trình sửa cùng một chỗ, nên là một bước hoàn tác.
    SetInfo {
        name: String,
        info: ShowInfo,
    },
    /// Chèn cue vào vị trí `at`, tính từ 0. Mã cue và mã lệnh luôn được cấp mới.
    InsertCue {
        at: usize,
        cue: Cue,
    },
    UpdateCue {
        cue: Cue,
    },
    SetAfter {
        id: String,
        after: AfterCue,
    },
    /// Đưa cue tới vị trí `to` trong danh sách sau khi đã nhấc nó ra.
    MoveCue {
        id: String,
        to: usize,
    },
    DeleteCue {
        id: String,
    },
    AddItems {
        id: String,
        items: Vec<CueItem>,
    },
    /// Đặt thời lượng theo tổng các lệnh. `id` rỗng là mọi cue.
    LengthFromCommands {
        id: Option<String>,
    },
    SetOverlays {
        overlays: ShowOverlays,
    },
    SetCategoryLabels {
        labels: BTreeMap<String, String>,
    },
    SetMixer {
        mixer: MixerSetup,
    },
    SetReplay {
        replay: ReplaySetup,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum EditError {
    CueNotFound,
    NameEmpty,
    NameTooLong,
    /// Lệnh thiếu input hoặc địa chỉ.
    CommandIncomplete,
    /// Đang phát thì không đổi thứ tự, thêm hay bớt cue (BR-07).
    Playing,
}

const MAX_PLAN_NAME: usize = 200;
const MAX_CUE_NAME: usize = 100;

impl Plan {
    pub fn apply(&self, edit: PlanEdit) -> Result<Plan, EditError> {
        let mut next = self.clone();
        match edit {
            PlanEdit::Rename { name } => next.name = checked_name(&name, MAX_PLAN_NAME)?,
            PlanEdit::SetInfo { name, mut info } => {
                next.name = checked_name(&name, MAX_PLAN_NAME)?;
                info.start %= 86_400;
                info.still_seconds = info.still_seconds.clamp(1, 3600);
                info.fade.ms = info.fade.ms.min(10_000);
                info.fade.level = info.fade.level.min(100);
                info.buses.sort_unstable();
                info.buses.dedup();
                // Giao diện không biết phần này, nên không được để nó xóa mất.
                info.kept = std::mem::take(&mut next.info.kept);
                next.info = info;
            }
            PlanEdit::InsertCue { at, cue } => {
                let cue = checked_cue(cue.with_new_ids())?;
                next.cues.insert(at.min(next.cues.len()), Arc::new(cue));
            }
            PlanEdit::UpdateCue { mut cue } => {
                let index = self.index_of(&cue.id)?;
                cue.kept = self.cues[index].kept.clone();
                next.cues[index] = Arc::new(checked_cue(cue)?);
            }
            PlanEdit::SetAfter { id, after } => {
                let index = self.index_of(&id)?;
                Arc::make_mut(&mut next.cues[index]).after = after;
            }
            PlanEdit::MoveCue { id, to } => {
                let cue = next.cues.remove(self.index_of(&id)?);
                next.cues.insert(to.min(next.cues.len()), cue);
            }
            PlanEdit::DeleteCue { id } => {
                next.cues.remove(self.index_of(&id)?);
            }
            PlanEdit::AddItems { id, items } => {
                let index = self.index_of(&id)?;
                let cue = Arc::make_mut(&mut next.cues[index]);
                for mut item in items {
                    check_item(&item)?;
                    item.id = new_id();
                    cue.items.push(item);
                }
            }
            PlanEdit::LengthFromCommands { id } => {
                let only = id.map(|id| self.index_of(&id)).transpose()?;
                for (index, cue) in next.cues.iter_mut().enumerate() {
                    if only.is_some_and(|i| i != index) {
                        continue;
                    }
                    if let Some(length) = cue.commands_length(self.info.still_seconds)
                        && length != cue.length
                    {
                        Arc::make_mut(cue).length = length;
                    }
                }
            }
            PlanEdit::SetOverlays { mut overlays } => {
                overlays.channels = overlay::tidy(overlays.channels, |o| o.channel);
                overlays.extras = overlay::tidy_extras(overlays.extras);
                next.overlays = overlays;
            }
            PlanEdit::SetCategoryLabels { labels } => {
                next.category_labels = overlay::tidy_labels(labels);
            }
            PlanEdit::SetMixer { mixer } => next.mixer = mixer.tidy(),
            PlanEdit::SetReplay { replay } => next.replay = replay.tidy(),
        }
        Ok(next)
    }

    fn index_of(&self, id: &str) -> Result<usize, EditError> {
        self.cues
            .iter()
            .position(|c| c.id == id)
            .ok_or(EditError::CueNotFound)
    }
}

fn checked_name(name: &str, max: usize) -> Result<String, EditError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(EditError::NameEmpty);
    }
    if name.chars().count() > max {
        return Err(EditError::NameTooLong);
    }
    Ok(name.to_owned())
}

fn checked_cue(mut cue: Cue) -> Result<Cue, EditError> {
    cue.name = checked_name(&cue.name, MAX_CUE_NAME)?;
    cue.overlays = overlay::tidy(cue.overlays, |o| o.channel);
    for item in &mut cue.items {
        check_item(item)?;
        if item.id.is_empty() {
            item.id = new_id();
        }
    }
    Ok(cue)
}

fn check_item(item: &CueItem) -> Result<(), EditError> {
    let complete = match &item.body {
        ItemBody::Vmix {
            function, input, ..
        } => {
            // Hàm lạ từ file cũ thì không biết có cần input hay không, nên cho qua.
            !function.is_empty()
                && (input.is_some() || !catalog::find(function).is_some_and(|f| f.needs_input))
        }
        ItemBody::Http { url, .. } => !url.trim().is_empty(),
        ItemBody::Text => !item.label.trim().is_empty(),
        ItemBody::LineBreak => true,
    };
    complete.then_some(()).ok_or(EditError::CommandIncomplete)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bus, InputRef, Sound, VolumeFade};

    fn cue(name: &str, length: u32) -> Cue {
        Cue {
            name: name.into(),
            length,
            ..Default::default()
        }
    }

    fn command(function: &str, hold: Option<u64>) -> CueItem {
        let mut item = CueItem::new("", ItemBody::vmix(function, Some(InputRef::default())));
        if let ItemBody::Vmix { hold_ms, .. } = &mut item.body {
            *hold_ms = hold;
        }
        item
    }

    fn plan(cues: &[(&str, u32)]) -> Plan {
        let mut plan = Plan::new("Thử");
        for (name, length) in cues {
            let at = plan.cues.len();
            plan = plan
                .apply(PlanEdit::InsertCue {
                    at,
                    cue: cue(name, *length),
                })
                .unwrap();
        }
        plan
    }

    fn names(plan: &Plan) -> String {
        plan.cues.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn times_follow_order_and_cross_midnight() {
        let mut p = plan(&[("A", 1200), ("B", 60)]);
        p.info.start = 23 * 3600 + 50 * 60;
        let t = p.timing();
        assert_eq!(
            t[0].end,
            86_400 + 600,
            "TC-02: 23:50 + 20 phút là 00:10 hôm sau"
        );
        assert_eq!(t[1].start, t[0].end);
        assert_eq!(p.total(), 1260);
    }

    #[test]
    fn sound_follows_the_show_and_each_command() {
        let p = plan(&[("A", 1)]);
        let info = ShowInfo {
            buses: vec![Bus::C, Bus::A, Bus::C, Bus::M],
            fade: VolumeFade {
                on: true,
                ..p.info.fade
            },
            ..p.info.clone()
        };
        let name = p.name.clone();
        let p = p.apply(PlanEdit::SetInfo { name, info }).unwrap();
        assert_eq!(p.info.buses, [Bus::M, Bus::A, Bus::C]);

        let mut item = CueItem::new("", ItemBody::vmix("Cut", None));
        let sound = p.sound_for(&item);
        assert_eq!((sound.fade.is_some(), sound.buses.len()), (true, 3));
        // Lệnh riêng tắt được cả hai, mỗi thứ một ô (BR-28).
        if let ItemBody::Vmix {
            no_fade, no_bus, ..
        } = &mut item.body
        {
            (*no_fade, *no_bus) = (true, true);
        }
        assert_eq!(p.sound_for(&item), Sound::default());
        let text = CueItem::new("", ItemBody::Text);
        assert_eq!(p.sound_for(&text), Sound::default());
    }

    #[test]
    fn moves_inserts_and_deletes() {
        let p = plan(&[("A", 1), ("B", 1), ("C", 1)]);
        let id = p.cues[0].id.clone();
        let moved = p
            .apply(PlanEdit::MoveCue {
                id: id.clone(),
                to: 2,
            })
            .unwrap();
        assert_eq!(names(&moved), "BCA");
        let far = p
            .apply(PlanEdit::MoveCue {
                id: id.clone(),
                to: 99,
            })
            .unwrap();
        assert_eq!(names(&far), "BCA");
        let gone = moved.apply(PlanEdit::DeleteCue { id }).unwrap();
        assert_eq!(names(&gone), "BC");
        assert_eq!(
            names(&p),
            "ABC",
            "kế hoạch gốc không đổi, dùng cho hoàn tác"
        );
        let missing = p.apply(PlanEdit::DeleteCue { id: "x".into() });
        assert_eq!(missing.unwrap_err(), EditError::CueNotFound);
    }

    #[test]
    fn copies_never_share_ids() {
        let mut original = cue("A", 1);
        original.items = vec![command("Cut", None)];
        let p = plan(&[])
            .apply(PlanEdit::InsertCue {
                at: 0,
                cue: original,
            })
            .unwrap();
        let copy = Cue::clone(&p.cues[0]);
        let p = p.apply(PlanEdit::InsertCue { at: 1, cue: copy }).unwrap();
        assert_ne!(p.cues[0].id, p.cues[1].id);
        assert_ne!(p.cues[0].items[0].id, p.cues[1].items[0].id);
    }

    #[test]
    fn length_comes_from_on_air_commands() {
        let mut c = cue("A", 300);
        // FR-12: ba clip 10, 7, 12 giây cho 00:29. Lệnh âm thanh không tính.
        c.items = vec![
            command("Cut", Some(10_000)),
            command("AudioOn", Some(99_000)),
            command("Fade", Some(7_000)),
            command("Cut", Some(12_000)),
        ];
        let p = plan(&[("B", 60)])
            .apply(PlanEdit::InsertCue { at: 0, cue: c })
            .unwrap();
        let p = p.apply(PlanEdit::LengthFromCommands { id: None }).unwrap();
        assert_eq!(p.cues[0].length, 29);
        assert_eq!(p.cues[1].length, 60, "cue không có lệnh thì giữ nguyên");
        assert_eq!(cue("x", 0).commands_length(5), None);
        let still = Cue {
            items: vec![command("Cut", None)],
            ..Default::default()
        };
        assert_eq!(
            still.commands_length(5),
            Some(5),
            "camera lấy thời lượng mặc định"
        );
    }

    #[test]
    fn rejects_incomplete_data() {
        let p = plan(&[("A", 1)]);
        let id = p.cues[0].id.clone();
        let add = |body| {
            let item = CueItem::new("", body);
            p.apply(PlanEdit::AddItems {
                id: id.clone(),
                items: vec![item],
            })
        };
        let vmix = |function: &str| ItemBody::vmix(function, None);
        assert_eq!(add(vmix("Cut")).unwrap_err(), EditError::CommandIncomplete);
        assert_eq!(
            add(ItemBody::Text).unwrap_err(),
            EditError::CommandIncomplete
        );
        assert!(add(vmix("FadeToBlack")).is_ok());
        assert!(add(vmix("HàmMới")).is_ok());
        let rename = |name: &str| p.apply(PlanEdit::Rename { name: name.into() });
        assert_eq!(rename("  ").unwrap_err(), EditError::NameEmpty);
        assert_eq!(
            rename(&"ă".repeat(201)).unwrap_err(),
            EditError::NameTooLong
        );
        assert!(rename(&"ă".repeat(200)).is_ok());
    }

    #[test]
    fn catalog_has_no_duplicates() {
        let mut seen: Vec<_> = catalog::CATALOG.iter().map(|f| f.name).collect();
        let count = seen.len();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), count);
    }
}
