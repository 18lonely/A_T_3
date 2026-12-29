//! Tally của một input, để bật đèn trên camera và đầu ra tally.

use std::time::{Duration, Instant};

use domain::InputRef;
use vmix::Tally;

use crate::{ConnectionView, Phase, commands::same_input};

/// Mất kết nối chớp nhoáng thì đèn giữ nguyên. Lâu hơn mức này thì tắt, vì không còn biết input
/// nào đang lên sóng, mà đèn đỏ sai cũng tệ như không có đèn.
pub(crate) const GRACE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Follow {
    last: Tally,
    lost: Option<Instant>,
}

impl Follow {
    /// Tally lúc này. Vế sau là lúc phải hỏi lại dù không có gì đổi.
    pub fn read(
        &mut self,
        view: &ConnectionView,
        input: Option<&InputRef>,
        now: Instant,
    ) -> (Tally, Option<Instant>) {
        let connected = view.phase == Phase::Connected;
        if let (true, Some(vmix)) = (connected, &view.vmix) {
            let mut inputs = vmix.inputs.iter();
            let found = input.and_then(|wanted| inputs.find(|i| same_input(i, wanted)));
            self.last = found.map_or(Tally::Off, |input| input.tally);
            self.lost = None;
            return (self.last, None);
        }
        let until = *self.lost.get_or_insert(now) + GRACE;
        if view.phase != Phase::Retrying || now >= until {
            self.last = Tally::Off;
            return (Tally::Off, None);
        }
        (self.last, Some(until))
    }
}
