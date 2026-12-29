//! Thời lượng từng mục của Video List. vMix chỉ cho biết thời lượng của mục đang chọn, nên app
//! nhớ những gì đã biết và ghép vào mỗi lần đọc trạng thái.

use std::{collections::HashMap, sync::Mutex};

use tokio::sync::Notify;
use vmix::{Input, VmixState};

#[derive(Default)]
pub struct ItemLengths {
    /// Theo `ListItem::key`, nên đổi thứ tự trong vMix vẫn đúng.
    known: Mutex<HashMap<String, u64>>,
    pub(crate) changed: Notify,
}

impl ItemLengths {
    pub(crate) fn learn(&self, items: impl IntoIterator<Item = (String, u64)>) {
        let mut known = self.known.lock().unwrap();
        let mut changed = false;
        for (key, ms) in items {
            changed |= ms > 0 && known.insert(key, ms) != Some(ms);
        }
        drop(known);
        if changed {
            self.changed.notify_one();
        }
    }

    /// Học thời lượng của mục đang chọn rồi điền mọi mục đã biết. `before` là lần đọc trước.
    pub(crate) fn fill(&self, state: &mut VmixState, before: Option<&VmixState>) {
        let mut known = self.known.lock().unwrap();
        for input in state.inputs.iter_mut().filter(|i| !i.items.is_empty()) {
            if let Some(selected) = input.selected
                && input.duration_ms > 0
                && !just_selected(input, before)
                && let Some(item) = input.item(selected)
            {
                known.insert(item.key.clone(), input.duration_ms);
            }
            for item in &mut input.items {
                item.duration_ms = known.get(&item.key).copied();
            }
        }
    }
}

/// Vừa đổi mục: vMix có thể còn báo thời lượng của mục cũ, đợi lần đọc sau.
fn just_selected(input: &Input, before: Option<&VmixState>) -> bool {
    let old = before.and_then(|state| state.inputs.iter().find(|i| i.key == input.key));
    old.is_some_and(|old| old.selected != input.selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(selected: u32, duration: u64, items: &str) -> VmixState {
        let xml = format!(
            "<vmix><inputs><input key=\"k\" number=\"1\" type=\"VideoList\" title=\"QC\" \
             duration=\"{duration}\" selectedIndex=\"{selected}\"><list>{items}</list></input>\
             </inputs></vmix>"
        );
        vmix::parse_state(&xml).unwrap()
    }

    fn durations(state: &VmixState) -> Vec<Option<u64>> {
        state.inputs[0]
            .items
            .iter()
            .map(|i| i.duration_ms)
            .collect()
    }

    #[test]
    fn learns_the_selected_item_and_follows_files_when_reordered() {
        let lengths = ItemLengths::default();
        let ab = "<item>a</item><item>b</item>";
        let mut first = state(1, 9000, ab);
        lengths.fill(&mut first, None);
        assert_eq!(durations(&first), [Some(9000), None]);

        // Lần đọc ngay sau khi đổi mục có thể còn thời lượng cũ.
        let mut second = state(2, 9000, ab);
        lengths.fill(&mut second, Some(&first));
        assert_eq!(durations(&second), [Some(9000), None]);
        let mut third = state(2, 4000, ab);
        lengths.fill(&mut third, Some(&second));
        assert_eq!(durations(&third), [Some(9000), Some(4000)]);

        let mut moved = state(1, 4000, "<item>b</item><item>a</item>");
        lengths.fill(&mut moved, Some(&third));
        assert_eq!(durations(&moved), [Some(4000), Some(9000)]);
    }

    #[test]
    fn ignores_items_without_a_length() {
        let lengths = ItemLengths::default();
        lengths.learn([("k-1".to_owned(), 0)]);
        assert!(lengths.known.lock().unwrap().is_empty());
    }
}
