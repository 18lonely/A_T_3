use domain::{Cue, InputRef, OVERLAY_CHANNELS, Plan};

use super::{Effect, InputLengths};

/// Những overlay app đã tự bật. So với tập cần bật để chỉ gửi phần khác nhau: nhảy cue
/// thì logo không nháy (TC-06).
#[derive(Clone, Default)]
pub(super) struct Overlays([Slot; OVERLAY_CHANNELS]);

#[derive(Clone, Default)]
struct Slot {
    sent: Option<InputRef>,
    /// Lệnh gần nhất không chắc đã tới vMix. Vào cue kế thì gửi lại.
    unsure: bool,
}

impl Slot {
    fn shows(&self, input: Option<&InputRef>) -> bool {
        match (&self.sent, input) {
            (None, None) => true,
            (Some(sent), Some(input)) => sent.same(input),
            _ => false,
        }
    }
}

impl Overlays {
    /// Đưa mọi kênh về đúng những gì `cue` cần. `None` là đã hết chương trình, tắt cả hai cấp.
    ///
    /// `entering` khi vừa vào cue hoặc vừa dừng, là lúc gửi lại các lệnh chưa chắc đã tới.
    pub fn set(
        &mut self,
        cue: Option<&Cue>,
        plan: &Plan,
        inputs: Option<&InputLengths>,
        entering: bool,
        out: &mut Vec<Effect>,
    ) {
        if !plan.overlays.auto {
            // Không tự chuyển nữa: để nguyên những gì đang hiện và quên chúng đi.
            *self = Self::default();
            return;
        }
        for (channel, slot) in (1..).zip(&mut self.0) {
            let wanted = cue
                .and_then(|cue| plan.overlay_during(cue, channel))
                // Input vMix không có thì gửi chỉ sinh lỗi.
                .filter(|input| inputs.is_none_or(|inputs| inputs.get(input).is_some()));
            if slot.shows(wanted) && !(entering && slot.unsure) {
                continue;
            }
            *slot = Slot {
                sent: wanted.cloned(),
                unsure: false,
            };
            out.push(Effect::Overlay {
                channel,
                input: slot.sent.clone(),
            });
        }
    }

    pub fn unsure(&mut self, channel: u8) {
        if let Some(slot) = usize::from(channel)
            .checked_sub(1)
            .and_then(|i| self.0.get_mut(i))
        {
            slot.unsure = true;
        }
    }

    /// `on_air(kênh, input)` là những gì vMix báo. Kênh nào khác thì coi như chưa chắc.
    pub fn check(&mut self, on_air: impl Fn(u8, &InputRef) -> bool) {
        for (channel, slot) in (1..).zip(&mut self.0) {
            if slot.sent.as_ref().is_some_and(|i| !on_air(channel, i)) {
                slot.unsure = true;
            }
        }
    }

    /// Đi qua vài cue trong cùng một lúc thì mỗi kênh chỉ cần lệnh cuối, và không cần lệnh
    /// nào nếu kênh trở lại đúng như trước. `self` là trạng thái trước bước này.
    pub fn simplify(&self, effects: &mut Vec<Effect>) {
        let mut seen = [false; OVERLAY_CHANNELS];
        let mut index = effects.len();
        while let Some(last) = index.checked_sub(1) {
            index = last;
            let Effect::Overlay { channel, input } = &effects[index] else {
                continue;
            };
            let channel = usize::from(*channel) - 1;
            let slot = &self.0[channel];
            let useless = slot.shows(input.as_ref()) && !slot.unsure;
            if std::mem::replace(&mut seen[channel], true) || useless {
                effects.remove(index);
            }
        }
    }
}
