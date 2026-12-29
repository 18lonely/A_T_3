//! Giữ máy không ngủ (F-16).

use std::{
    sync::{Mutex, mpsc},
    thread::{self, JoinHandle},
};

/// Windows gắn yêu cầu này với luồng đã gọi và tự bỏ khi luồng đó kết thúc, nên phải giữ
/// một luồng riêng cho tới lúc tắt.
#[derive(Default)]
pub struct StayAwake(Mutex<Option<Holder>>);

struct Holder {
    release: mpsc::Sender<()>,
    thread: JoinHandle<()>,
}

impl StayAwake {
    pub fn on(&self) -> bool {
        self.0.lock().unwrap().is_some()
    }

    /// Trả về trạng thái sau khi đổi. Vẫn là `false` khi Windows từ chối.
    pub fn set(&self, on: bool) -> bool {
        let mut holder = self.0.lock().unwrap();
        if !on {
            if let Some(Holder { release, thread }) = holder.take() {
                drop(release);
                let _ = thread.join();
            }
        } else if holder.is_none() {
            *holder = hold();
        }
        holder.is_some()
    }
}

fn hold() -> Option<Holder> {
    let (release, released) = mpsc::channel::<()>();
    let (ready, started) = mpsc::channel();
    let thread = thread::spawn(move || {
        // Màn hình tắt giữa show cũng tệ như máy ngủ, nên giữ cả hai.
        let awake = keepawake::Builder::default()
            .display(true)
            .idle(true)
            .create();
        let _ = ready.send(awake.is_ok());
        if awake.is_ok() {
            let _ = released.recv();
        }
    });
    started
        .recv()
        .unwrap_or(false)
        .then_some(Holder { release, thread })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_on_and_off_any_number_of_times() {
        let awake = StayAwake::default();
        for on in [true, true, false, false, true] {
            assert_eq!(awake.set(on), on);
            assert_eq!(awake.on(), on);
        }
    }
}
