//! Bộ dựng chung cho các bài thử bàn điều khiển, chạy với vMix giả lập qua loopback.
#![allow(dead_code)]

use std::{path::Path, sync::Arc, time::Duration};

use app_core::{Connection, ConnectionView, Endpoint, Phase, Player, Timing};
use domain::{InputRef, Plan};
use tokio::time::{sleep, timeout};
use vmix::VmixState;
use vmix_sim::{Sim, SimOptions};

pub const KEY: &str = "5e1f0000-0000-4000-8000-0000000000";

pub struct Rig {
    pub sim: Sim,
    pub connection: Connection,
    pub player: Player,
}

pub fn key(number: u32) -> String {
    format!("{KEY}{number:02x}")
}

pub fn input(number: u32) -> InputRef {
    InputRef {
        key: key(number),
        number,
        ..Default::default()
    }
}

pub async fn rig(options: SimOptions, logs: Option<&Path>) -> Rig {
    let sim = Sim::start(options).unwrap();
    let connection = Connection::spawn(Timing {
        first_retry: Duration::from_millis(50),
        retry: Duration::from_millis(100),
        ..Default::default()
    });
    let player = Player::spawn(
        &connection,
        Duration::from_millis(600),
        logs.map(Into::into),
    );
    connection.connect(Endpoint {
        host: "127.0.0.1".into(),
        http_port: sim.http_port,
        push_port: sim.push_port.unwrap_or(1),
    });
    let rig = Rig {
        sim,
        connection,
        player,
    };
    rig.view("nối được", |v| {
        v.phase == Phase::Connected && v.live_tally
    })
    .await;
    rig
}

impl Rig {
    pub async fn view(
        &self,
        what: &str,
        check: impl Fn(&ConnectionView) -> bool,
    ) -> Arc<ConnectionView> {
        let mut view = self.connection.view();
        let found = timeout(Duration::from_secs(8), view.wait_for(|v| check(v))).await;
        match found {
            Ok(view) => view.unwrap().clone(),
            Err(_) => panic!("không thấy: {what}"),
        }
    }

    pub async fn vmix(&self, what: &str, check: impl Fn(&VmixState) -> bool) {
        self.view(what, |v| v.vmix.as_ref().is_some_and(&check))
            .await;
    }

    pub fn open(&self, change: impl FnOnce(&mut Plan)) {
        let mut plan = Plan::new("Thử");
        change(&mut plan);
        self.player.set_plan(Some(Arc::new(plan)));
    }

    /// Các lệnh vMix đã nhận, viết gọn.
    pub fn sent(&self) -> Vec<String> {
        let lines = self.sim.commands().into_iter();
        lines
            .map(|(_, line)| line.replace("Function=", "").replace(KEY, "#"))
            .collect()
    }

    /// Chờ vMix nhận đúng các lệnh này, theo thứ tự.
    pub async fn expect(&self, wanted: &[&str]) {
        for _ in 0..400 {
            if self.sent().len() >= wanted.len() {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(self.sent(), wanted);
    }

    pub fn volume(&self, number: usize) -> u8 {
        let mut volume = 0;
        self.sim
            .change(|show| volume = show.inputs[number - 1].volume());
        volume
    }

    pub async fn volume_becomes(&self, number: usize, level: u8) {
        for _ in 0..400 {
            if self.volume(number) == level {
                return;
            }
            sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(self.volume(number), level, "input {number}");
    }
}
