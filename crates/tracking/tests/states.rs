//! Từng mũi tên của sơ đồ 10.5, cộng BR-37 và hành vi khi lên sóng (FR-52).

use std::time::{Duration, Instant};

use tracking::{Air, FRESH, Face, OnAir, Shot, State, Step, Tracker, Why};

/// Người dẫn đứng lệch phải.
const HOST: Face = Face {
    x: 0.8,
    y: 0.5,
    width: 0.1,
    height: 0.3,
};
const GUEST: Face = Face { x: 0.2, ..HOST };

struct Bench {
    tracker: Tracker,
    now: Instant,
    air: Air,
    /// Các trạng thái đã qua, không lặp.
    path: Vec<State>,
    returns: u32,
    last: Step,
    next_frame: Instant,
    every: Duration,
}

/// Khung vừa chụp, mười khung mỗi giây.
fn shot(at: Instant, still: Option<Instant>) -> Shot {
    Shot {
        at,
        oldest: at - Duration::from_millis(100),
        still,
    }
}

fn bench(on_air: OnAir, returns: bool, air: Air) -> Bench {
    let now = Instant::now();
    Bench {
        tracker: Tracker::new(on_air, returns, false, now),
        now,
        air,
        path: vec![State::Starting],
        returns: 0,
        last: Step {
            speed: [0.0; 2],
            seen: None,
            go: false,
        },
        next_frame: now,
        every: Duration::from_millis(100),
    }
}

impl Bench {
    /// Chạy `ms` mili giây. `faces` là `None` khi không có khung nào tới.
    fn run(&mut self, ms: u64, faces: Option<&[Face]>) {
        for _ in 0..ms / 50 {
            if self.now >= self.next_frame {
                self.next_frame = self.now + self.every;
                if let Some(faces) = faces {
                    self.tracker.look(faces, shot(self.now, None), self.now);
                }
            }
            self.last = self.tracker.tick(self.air, self.now);
            self.returns += u32::from(self.last.go);
            let state = self.tracker.state();
            if self.path.last() != Some(&state) {
                self.path.push(state);
            }
            self.now += Duration::from_millis(50);
        }
    }

    fn state(&self) -> State {
        self.tracker.state()
    }

    fn moving(&self) -> bool {
        self.last.speed != [0.0; 2]
    }

    /// Bắt đầu từ lúc đang bám.
    fn following(on_air: OnAir, returns: bool, air: Air) -> Self {
        let mut bench = bench(on_air, returns, air);
        bench.run(1000, Some(&[HOST]));
        assert_eq!(
            bench.path,
            [State::Starting, State::Searching, State::Following]
        );
        assert!(bench.last.speed[0] > 0.0, "mặt ở bên phải thì quay phải");
        bench
    }
}

#[test]
fn no_picture_is_an_error_and_a_picture_clears_it() {
    let mut b = bench(OnAir::Gentle, true, Air::Off);
    b.run(4900, None);
    assert_eq!(b.state(), State::Starting);
    b.run(300, None);
    assert_eq!(
        (b.state(), b.tracker.why()),
        (State::Failed, Some(Why::NoPicture))
    );
    b.tracker.retry(b.now);
    assert_eq!(b.state(), State::Starting);
    b.run(300, Some(&[]));
    assert_eq!((b.state(), b.tracker.why()), (State::Searching, None));
    // Nguồn hình tự báo lỗi thì không phải chờ.
    b.tracker.fail(b.now);
    assert_eq!(b.state(), State::Failed);
    // Có hình lại mà chưa ai gọi `retry` thì vẫn chạy tiếp.
    b.run(300, Some(&[]));
    assert_eq!(b.state(), State::Searching);
}

#[test]
fn a_face_seen_again_in_time_is_followed_without_going_home() {
    let mut b = Bench::following(OnAir::Gentle, true, Air::Off);
    b.run(2000, Some(&[]));
    assert_eq!(b.state(), State::Lost);
    b.run(600, Some(&[HOST]));
    assert_eq!((b.state(), b.returns), (State::Following, 0));
}

#[test]
fn one_missed_detection_is_not_a_lost_face() {
    let mut b = Bench::following(OnAir::Gentle, true, Air::Off);
    for _ in 0..5 {
        b.run(200, Some(&[]));
        assert_eq!(b.state(), State::Following);
        b.run(200, Some(&[HOST]));
    }
    assert_eq!(b.path.len(), 3);
}

#[test]
fn a_lost_face_sends_the_camera_home_once_then_it_searches() {
    let mut b = Bench::following(OnAir::Gentle, true, Air::Off);
    b.run(2300, Some(&[]));
    assert_eq!((b.state(), b.returns), (State::Lost, 0), "chưa đủ 2,5 giây");
    b.run(1200, Some(&[]));
    assert_eq!((b.state(), b.returns), (State::Returning, 1));
    // Trong lúc camera đang về, thấy mặt cũng không giành lại camera.
    b.run(2000, Some(&[HOST]));
    assert!(b.state() == State::Returning && !b.moving());
    b.run(1500, Some(&[]));
    assert_eq!((b.state(), b.returns), (State::Searching, 1));
    b.run(20_000, Some(&[]));
    assert_eq!(
        (b.state(), b.returns),
        (State::Searching, 1),
        "chỉ về một lần"
    );
    b.run(1000, Some(&[HOST]));
    assert_eq!(b.state(), State::Following);
}

#[test]
fn staying_put_when_the_face_is_lost() {
    let mut b = Bench::following(OnAir::Gentle, false, Air::Off);
    b.run(5000, Some(&[]));
    assert_eq!(
        (b.state(), b.returns, b.moving()),
        (State::Searching, 0, false)
    );
}

/// FR-52: đang lên sóng ở chế độ nhẹ nhàng thì không tự về Home. Rời sóng rồi mới về.
#[test]
fn gentle_never_goes_home_on_air() {
    for air in [Air::On, Air::Unknown] {
        let mut b = Bench::following(OnAir::Gentle, true, air);
        b.run(30_000, Some(&[]));
        assert_eq!((b.state(), b.returns, b.moving()), (State::Lost, 0, false));
        b.run(1000, Some(&[GUEST]));
        assert_eq!(b.state(), State::Following, "thấy ai thì bám lại người đó");
        b.run(10_000, Some(&[]));
        b.air = Air::Off;
        b.run(200, Some(&[]));
        assert_eq!((b.state(), b.returns), (State::Returning, 1));
    }
    let mut b = Bench::following(OnAir::Normal, true, Air::On);
    b.run(4000, Some(&[]));
    assert_eq!(b.returns, 1, "chế độ bình thường thì vẫn về");
}

#[test]
fn stand_still_on_air_and_follow_again_off_air() {
    let mut b = Bench::following(OnAir::Still, true, Air::Off);
    b.air = Air::On;
    b.run(600, Some(&[HOST]));
    assert_eq!((b.state(), b.moving()), (State::Still, false));
    b.run(10_000, Some(&[HOST]));
    b.run(10_000, Some(&[]));
    assert_eq!((b.state(), b.returns, b.moving()), (State::Still, 0, false));
    b.run(1000, Some(&[HOST]));
    b.air = Air::Off;
    b.run(300, Some(&[HOST]));
    assert_eq!(b.state(), State::Following);
    // Không biết có đang lên sóng hay không thì cũng đứng yên.
    b.air = Air::Unknown;
    b.run(600, Some(&[HOST]));
    assert_eq!((b.state(), b.moving()), (State::Still, false));
}

/// BR-37: tay người dừng tự bám ngay, và nghỉ 4 giây kể từ lần chạm cuối.
#[test]
fn a_hand_pauses_tracking_for_four_seconds() {
    let mut b = Bench::following(OnAir::Gentle, true, Air::Off);
    for _ in 0..20 {
        b.tracker.hand(b.now);
        b.run(100, Some(&[HOST]));
        assert_eq!((b.state(), b.moving()), (State::Hand, false));
    }
    b.run(3800, Some(&[HOST]));
    assert_eq!((b.state(), b.moving()), (State::Hand, false));
    b.run(200, Some(&[HOST]));
    assert!(matches!(b.state(), State::Searching));
    b.run(1000, Some(&[HOST]));
    assert_eq!((b.state(), b.moving()), (State::Following, true));
    let last = &b.path[b.path.len() - 3..];
    assert_eq!(last, [State::Hand, State::Searching, State::Following]);
}

/// Tay người cũng dừng cả lúc đang mất mặt, đang tìm và đang về Home.
#[test]
fn a_hand_wins_in_every_state() {
    let mut b = Bench::following(OnAir::Gentle, true, Air::Off);
    b.run(2000, Some(&[]));
    b.tracker.hand(b.now);
    b.run(3900, Some(&[]));
    assert_eq!(
        (b.state(), b.returns),
        (State::Hand, 0),
        "không về Home khi có người lái"
    );
    b.run(1000, Some(&[HOST]));
    b.run(3500, Some(&[]));
    assert_eq!(b.state(), State::Returning);
    b.tracker.hand(b.now);
    b.run(200, Some(&[]));
    assert_eq!(b.state(), State::Hand);
    // Hình vừa có lại giữa lúc tay còn giữ: vẫn phải nghỉ đủ.
    b.tracker.fail(b.now);
    b.tracker.hand(b.now);
    b.run(3000, Some(&[HOST]));
    assert_eq!((b.state(), b.moving()), (State::Hand, false));
}

/// Hình đứng: tốc độ về 0 trước khi khung cuối quá hạn, dù bộ nhận diện hay nguồn hình không báo gì.
#[test]
fn a_stalled_picture_stops_the_camera_in_time() {
    let mut b = Bench::following(OnAir::Normal, true, Air::Off);
    b.run(200, Some(&[HOST]));
    assert!(b.moving());
    let seen = b.last.seen.unwrap();
    while b.moving() {
        b.run(50, None);
    }
    let took = b.now - seen;
    assert!(took <= FRESH + Duration::from_millis(50), "{took:?}");
    b.run(2000, None);
    assert_eq!(
        (b.state(), b.tracker.why()),
        (State::Failed, Some(Why::NoPicture))
    );
}

#[test]
fn identical_frames_are_not_steered_by() {
    let mut b = Bench::following(OnAir::Gentle, true, Air::Off);
    for step in 0..26 {
        b.tracker.same(b.now);
        b.run(200, None);
        assert!(step < 2 || !b.moving());
    }
    assert_eq!(
        (b.state(), b.tracker.why()),
        (State::Failed, Some(Why::Frozen))
    );
    b.run(400, Some(&[]));
    assert_eq!(b.state(), State::Searching);
}

/// Bộ nén làm hình đứng vẫn nhấp nháy nhẹ: đang quay mà hình không nhúc nhích thì là hình đứng. Còn
/// camera đang đứng thì cảnh tĩnh là chuyện thường, vẫn phải bắt đầu quay được.
#[test]
fn a_picture_that_does_not_move_with_the_camera_is_frozen() {
    let mut b = Bench::following(OnAir::Gentle, true, Air::Off);
    b.run(1000, Some(&[HOST]));
    assert!(b.moving());
    let frozen = b.now;
    let mut stopped = None;
    for step in 0..30 {
        b.tracker.look(&[HOST], shot(b.now, Some(frozen)), b.now);
        for _ in 0..4 {
            b.run(50, None);
            if !b.moving() {
                stopped.get_or_insert(b.now - frozen);
            }
        }
        assert!(
            step < 3 || !b.moving(),
            "không được quay lại khi hình còn đứng"
        );
    }
    let took = stopped.unwrap();
    assert!(took <= FRESH + Duration::from_millis(50), "{took:?}");
    assert_eq!(
        (b.state(), b.tracker.why()),
        (State::Failed, Some(Why::Frozen))
    );
    b.run(1000, Some(&[HOST]));
    assert_eq!((b.state(), b.moving()), (State::Following, true));

    // Người đứng yên ở mép hình, cảnh không động đậy.
    let mut b = bench(OnAir::Gentle, true, Air::Off);
    let start = b.now;
    let mut turned = false;
    for _ in 0..8 {
        b.tracker.look(&[HOST], shot(b.now, Some(start)), b.now);
        b.run(100, None);
        turned |= b.moving();
    }
    assert!(turned);
    // Hình nhúc nhích theo thì quay tiếp.
    b.run(500, Some(&[HOST]));
    assert!(b.moving());
}

#[test]
fn a_picture_too_sparse_to_steer_by_is_said_so() {
    let mut b = Bench::following(OnAir::Gentle, true, Air::Off);
    b.every = Duration::from_millis(500);
    b.run(8000, Some(&[HOST]));
    assert_eq!(
        (b.state(), b.tracker.why(), b.moving()),
        (State::Failed, Some(Why::Sparse), false)
    );
    assert_eq!(
        b.path.iter().filter(|s| **s == State::Failed).count(),
        1,
        "không nhấp nháy"
    );
    b.every = Duration::from_millis(100);
    b.run(4000, Some(&[HOST]));
    assert_eq!(b.state(), State::Following);
    // Một lần khựng thì không sao.
    b.run(600, None);
    b.run(1000, Some(&[HOST]));
    assert_eq!(b.state(), State::Following);
}

#[test]
fn the_other_person_is_taken_only_after_the_first_is_really_gone() {
    let mut b = Bench::following(OnAir::Gentle, true, Air::Off);
    b.run(1000, Some(&[HOST, GUEST]));
    assert!(b.last.speed[0] > 0.0);
    b.run(2300, Some(&[GUEST]));
    assert_eq!(
        (b.state(), b.moving()),
        (State::Lost, false),
        "chưa nhảy sang người kia"
    );
    b.run(1200, Some(&[GUEST]));
    assert_eq!((b.state(), b.returns), (State::Following, 0));
    assert!(b.last.speed[0] < 0.0, "khách ở bên trái");
}

#[test]
fn a_camera_with_one_speed_for_both_axes_takes_turns() {
    let start = Instant::now();
    let mut tracker = Tracker::new(OnAir::Normal, true, true, start);
    let far = Face {
        x: 0.9,
        y: 0.32,
        ..HOST
    };
    let mut both = 0;
    for step in 0..40u32 {
        let now = start + Duration::from_millis(50) * step;
        if step % 4 == 0 {
            tracker.look(&[far], shot(now, None), now);
        }
        let [pan, tilt] = tracker.tick(Air::Off, now).speed.map(f32::abs);
        if pan > 0.0 && tilt > 0.0 {
            both += 1;
            assert!(pan.min(tilt) >= 0.69 * pan.max(tilt), "{pan} {tilt}");
        }
    }
    assert!(both < 40);
}
