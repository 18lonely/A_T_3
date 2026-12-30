use domain::{CueOverlay, OverlayMode, ShowOverlay};

use super::*;

/// Chạy engine với đồng hồ giả và ghi lại mọi việc nó yêu cầu.
struct Stage {
    engine: Engine,
    plan: Plan,
    inputs: Option<InputLengths>,
    now: Ms,
    log: Vec<(Ms, String)>,
}

/// `(độ dài giây, sau cue, [(lệnh, giữ trong ms)])`. Cue tên "1", "2"… Lệnh tên "1a", "1b"…
type CueSpec<'a> = (u32, AfterCue, &'a [Option<Ms>]);

fn stage(cues: &[CueSpec]) -> Stage {
    let mut plan = Plan::new("Thử");
    for (index, (length, after, holds)) in cues.iter().enumerate() {
        let id = (index + 1).to_string();
        let items = holds.iter().zip('a'..).map(|(hold, letter)| {
            let mut body = ItemBody::vmix("Cut", None);
            if let ItemBody::Vmix { hold_ms, .. } = &mut body {
                *hold_ms = *hold;
            }
            CueItem {
                id: format!("{id}{letter}"),
                ..CueItem::new("", body)
            }
        });
        plan.cues.push(Arc::new(Cue {
            items: items.collect(),
            id,
            length: *length,
            after: *after,
            ..Default::default()
        }));
    }
    Stage {
        engine: Engine::default(),
        plan,
        inputs: None,
        now: 1000,
        log: Vec::new(),
    }
}

impl Stage {
    fn send(&mut self, event: Event) {
        let world = World {
            plan: &self.plan,
            inputs: self.inputs.as_ref(),
        };
        for effect in self.engine.step(event, self.now, &world) {
            let text = match effect {
                Effect::Entered(cue) => cue.id.clone(),
                Effect::Run(item) => item.id,
                Effect::Skipped(item) => format!("bỏ {}", item.id),
                Effect::Overlay { channel, input } => match input {
                    Some(input) => format!("kênh {channel} {}", input.key),
                    None => format!("tắt kênh {channel}"),
                },
                Effect::CancelPending => "hủy".into(),
                Effect::Ended => "hết".into(),
            };
            self.log.push((self.now - 1000, text));
        }
    }

    /// Chỉ thức dậy đúng những lúc engine yêu cầu, như app thật.
    fn run(&mut self, ms: Ms) {
        let until = self.now + ms;
        loop {
            let world = World {
                plan: &self.plan,
                inputs: self.inputs.as_ref(),
            };
            match self.engine.next_wake(&world).filter(|at| *at <= until) {
                Some(at) => {
                    assert!(at >= self.now);
                    self.now = at;
                    self.send(Event::Tick);
                }
                None => break,
            }
        }
        self.now = until;
    }

    fn play(&mut self) {
        self.send(Event::Play { from: None });
    }

    fn go(&mut self, held: Option<&str>) {
        let held = held.map(str::to_owned);
        self.send(Event::Go { held, from: None });
    }

    fn set_after(&mut self, index: usize, after: AfterCue) {
        Arc::make_mut(&mut self.plan.cues[index]).after = after;
        self.send(Event::Tick);
    }

    fn status(&self) -> Status {
        let world = World {
            plan: &self.plan,
            inputs: self.inputs.as_ref(),
        };
        self.engine.status(self.now, &world)
    }

    fn cue(&self) -> (State, String) {
        let status = self.status();
        (status.state, status.cue.unwrap_or_default())
    }

    #[track_caller]
    fn saw(&mut self, expected: &[(Ms, &str)]) {
        let log = std::mem::take(&mut self.log);
        let log: Vec<_> = log.iter().map(|(at, text)| (*at, text.as_str())).collect();
        assert_eq!(log, expected);
    }
}

use AfterCue::{Continue, LoopUntilGo, WaitGo};

#[test]
fn plays_every_cue_on_time_and_stops() {
    let mut s = stage(&[
        (10, Continue, &[Some(3000), None, Some(2000)]),
        // Lệnh dài hơn cue thì cue kéo dài theo lệnh (BR-13).
        (1, Continue, &[Some(4000)]),
        (2, Continue, &[]),
    ]);
    s.play();
    s.run(60_000);
    s.saw(&[
        (0, "1"),
        (0, "1a"),
        (3000, "1b"),
        (3000, "1c"),
        (10_000, "2"),
        (10_000, "2a"),
        (14_000, "3"),
        (16_000, "hết"),
    ]);
    assert_eq!(s.cue(), (State::Idle, String::new()));
}

#[test]
fn counts_commands_and_time_left() {
    let mut s = stage(&[(10, Continue, &[Some(3000), None, None])]);
    s.play();
    s.run(1000);
    let status = s.status();
    assert_eq!((status.done, status.commands), (1, 3));
    assert_eq!(status.remaining, Some(9000));
    assert_eq!(status.item.as_deref(), Some("1a"));
    s.run(2000);
    assert_eq!(s.status().done, 3);
}

#[test]
fn text_and_line_breaks_never_run() {
    let mut s = stage(&[(1, Continue, &[None])]);
    let cue = Arc::make_mut(&mut s.plan.cues[0]);
    cue.items.insert(0, CueItem::new("Nhắc MC", ItemBody::Text));
    cue.items.push(CueItem::new("", ItemBody::LineBreak));
    s.play();
    assert_eq!(s.status().commands, 1);
    s.saw(&[(0, "1"), (0, "1a")]);
}

#[test]
fn waits_for_go_then_moves_on() {
    let mut s = stage(&[(5, WaitGo, &[None]), (5, Continue, &[None])]);
    s.play();
    s.run(62_000);
    assert_eq!(s.cue(), (State::Holding, "1".into()));
    assert_eq!(s.status().remaining, None);
    s.go(Some("1"));
    assert_eq!(s.cue(), (State::Running, "2".into()));
    s.saw(&[(0, "1"), (0, "1a"), (62_000, "2"), (62_000, "2a")]);
}

#[test]
fn go_leaves_a_waiting_cue_before_its_time() {
    let mut s = stage(&[
        (300, WaitGo, &[Some(5000), None]),
        (300, WaitGo, &[]),
        (10, Continue, &[]),
        (10, LoopUntilGo, &[]),
    ]);
    s.play();
    // Đang tạm dừng thì GO không làm gì.
    s.run(1000);
    s.send(Event::Pause);
    s.go(Some("1"));
    assert_eq!(s.cue(), (State::Paused, "1".into()));
    s.play();
    // Lệnh 1b chưa tới giờ thì bỏ luôn.
    s.go(Some("1"));
    s.saw(&[(0, "1"), (0, "1a"), (1000, "hủy"), (1000, "2")]);
    assert_eq!(s.status().remaining, Some(300_000));
    // Bấm đúp, và người thứ hai vẫn thấy cue 1.
    s.run(200);
    s.go(Some("2"));
    s.run(200);
    s.go(Some("1"));
    assert_eq!(s.cue(), (State::Running, "2".into()));
    s.go(Some("2"));
    assert_eq!(s.cue(), (State::Running, "3".into()));
    // Cue tự động tiếp tục, và vòng đầu của cue lặp, vẫn chạy hết giờ.
    s.run(1000);
    s.go(Some("3"));
    assert_eq!(s.cue(), (State::Running, "3".into()));
    s.run(9000);
    s.go(Some("4"));
    assert_eq!(s.cue(), (State::Running, "4".into()));
}

#[test]
fn two_people_pressing_go_move_one_cue() {
    let mut s = stage(&[(1, WaitGo, &[]), (0, WaitGo, &[]), (0, WaitGo, &[])]);
    s.play();
    s.run(1000);
    s.go(Some("1"));
    assert_eq!(s.cue(), (State::Holding, "2".into()));
    // Người thứ hai vẫn thấy cue 1 đang giữ.
    s.run(400);
    s.go(Some("1"));
    assert_eq!(s.cue(), (State::Holding, "2".into()));
    s.go(None);
    assert_eq!(s.cue(), (State::Holding, "3".into()));
    // Bấm đúp: giao diện đã kịp thấy cue mới, vẫn không đi thêm.
    s.run(200);
    s.go(Some("3"));
    assert_eq!(s.cue(), (State::Holding, "3".into()));
    s.run(200);
    s.go(Some("3"));
    assert_eq!(s.cue().0, State::Idle);
    // GO tới sau khi chương trình đã hết thì không phát lại từ đầu.
    s.run(1000);
    s.go(Some("3"));
    assert_eq!(s.cue().0, State::Idle);
    s.go(None);
    assert_eq!(s.cue(), (State::Running, "1".into()));
}

#[test]
fn turning_wait_on_and_off_while_running() {
    let mut s = stage(&[(10, Continue, &[]), (10, Continue, &[]), (10, WaitGo, &[])]);
    s.play();
    // TC-03: còn 5 giây thì bật Chờ.
    s.run(5000);
    s.set_after(0, WaitGo);
    s.run(4999);
    assert_eq!(s.cue(), (State::Running, "1".into()));
    s.run(1);
    assert_eq!(s.cue(), (State::Holding, "1".into()));
    // TC-04: tắt Chờ khi đang giữ.
    s.run(3000);
    s.set_after(0, Continue);
    s.saw(&[(0, "1"), (13_000, "2")]);
    assert_eq!(s.status().remaining, Some(10_000));
}

#[test]
fn loops_until_go_without_flooding() {
    let mut s = stage(&[(0, LoopUntilGo, &[None]), (1, Continue, &[])]);
    s.play();
    s.run(3500);
    assert_eq!(s.cue(), (State::Looping, "1".into()));
    s.saw(&[
        (0, "1"),
        (0, "1a"),
        (1000, "1a"),
        (2000, "1a"),
        (3000, "1a"),
    ]);
    s.go(Some("1"));
    s.saw(&[(3500, "2")]);
    // Lặp cả cue, không chỉ phần lệnh.
    let mut s = stage(&[(4, LoopUntilGo, &[Some(1000), None])]);
    s.play();
    s.run(6000);
    s.saw(&[
        (0, "1"),
        (0, "1a"),
        (1000, "1b"),
        (4000, "1a"),
        (5000, "1b"),
    ]);
    s.set_after(0, WaitGo);
    s.run(5000);
    assert_eq!(s.cue(), (State::Holding, "1".into()));
    s.set_after(0, LoopUntilGo);
    assert_eq!(s.cue(), (State::Looping, "1".into()));
}

#[test]
fn pause_keeps_the_time_left() {
    let mut s = stage(&[(10, Continue, &[Some(4000), None]), (10, Continue, &[])]);
    s.play();
    s.run(3000);
    s.send(Event::Pause);
    assert_eq!(s.cue(), (State::Paused, "1".into()));
    s.run(3_600_000);
    assert_eq!(s.status().remaining, Some(7000));
    s.play();
    s.run(1000);
    s.saw(&[(0, "1"), (0, "1a"), (3_604_000, "1b")]);
    s.run(5999);
    assert_eq!(s.cue().1, "1");
    s.run(1);
    assert_eq!(s.cue().1, "2");
}

#[test]
fn wait_turned_off_while_paused_acts_on_resume() {
    let mut s = stage(&[(1, LoopUntilGo, &[]), (5, Continue, &[])]);
    s.play();
    s.run(1500);
    s.send(Event::Pause);
    s.set_after(0, Continue);
    s.go(Some("1"));
    assert_eq!(s.cue(), (State::Paused, "1".into()));
    s.play();
    assert_eq!(s.cue(), (State::Running, "2".into()));
}

#[test]
fn stop_and_jump_drop_what_is_left() {
    let mut s = stage(&[
        (10, Continue, &[Some(5000), None]),
        (10, Continue, &[None]),
        (10, Continue, &[]),
    ]);
    s.play();
    s.run(1000);
    s.send(Event::Jump("3".into()));
    s.run(1000);
    s.send(Event::Pause);
    s.send(Event::Jump("2".into()));
    s.run(1000);
    s.send(Event::Stop);
    s.run(60_000);
    s.saw(&[
        (0, "1"),
        (0, "1a"),
        (1000, "hủy"),
        (1000, "3"),
        (2000, "hủy"),
        (2000, "2"),
        (2000, "2a"),
        (3000, "hủy"),
        (3000, "hết"),
    ]);
    s.send(Event::Play {
        from: Some("2".into()),
    });
    assert_eq!(s.cue(), (State::Running, "2".into()));
}

#[test]
fn repeats_the_show_but_not_faster_than_once_a_second() {
    let mut s = stage(&[(1, Continue, &[]), (2, Continue, &[])]);
    s.send(Event::Repeat(true));
    s.play();
    s.run(3500);
    s.saw(&[(0, "1"), (1000, "2"), (3000, "1")]);
    s.send(Event::Repeat(false));
    s.run(10_000);
    s.saw(&[(4000, "2"), (6000, "hết")]);

    let mut s = stage(&[(0, Continue, &[]), (0, Continue, &[None])]);
    s.send(Event::Repeat(true));
    s.play();
    s.run(2000);
    s.saw(&[
        (0, "1"),
        (0, "2"),
        (0, "2a"),
        (1000, "1"),
        (1000, "2"),
        (1000, "2a"),
        (2000, "1"),
        (2000, "2"),
        (2000, "2a"),
    ]);
}

#[test]
fn edits_to_later_cues_apply_at_once() {
    let mut s = stage(&[
        (5, Continue, &[]),
        (5, Continue, &[None]),
        (5, Continue, &[]),
    ]);
    s.play();
    s.run(1000);
    let cue = Arc::make_mut(&mut s.plan.cues[1]);
    cue.length = 2;
    cue.items.clear();
    s.run(10_000);
    s.saw(&[(0, "1"), (5000, "2"), (7000, "3")]);
}

#[test]
fn a_cue_missing_an_input_sends_nothing_but_keeps_its_time() {
    let input = |key: &str| InputRef {
        key: key.into(),
        ..Default::default()
    };
    let mut s = stage(&[(3, Continue, &[None, None]), (3, Continue, &[None])]);
    for (cue, item, key) in [(0, 0, "có"), (0, 1, "mất"), (1, 0, "có")] {
        let cue = Arc::make_mut(&mut s.plan.cues[cue]);
        if let ItemBody::Vmix { input: slot, .. } = &mut cue.items[item].body {
            *slot = Some(input(key));
        }
    }
    let mut inputs = InputLengths::default();
    // Độ dài video lấy từ vMix khi lệnh không ghi "Giữ trong".
    inputs.add("có", 4, 5000);
    s.inputs = Some(inputs);
    s.play();
    assert!(s.status().silent);
    s.run(20_000);
    s.saw(&[(0, "1"), (5000, "2"), (5000, "2a"), (10_000, "hết")]);
}

#[test]
fn a_list_item_holds_for_its_own_length() {
    let mut s = stage(&[(1, WaitGo, &[None, None, None])]);
    for (item, number) in Arc::make_mut(&mut s.plan.cues[0])
        .items
        .iter_mut()
        .zip(["2", "3", "1"])
    {
        let mut body = ItemBody::vmix("SelectIndex", Some(input("qc")));
        if let ItemBody::Vmix { params, .. } = &mut body {
            params.insert("Value".into(), number.into());
        }
        item.body = body;
    }
    let mut inputs = InputLengths::default();
    // Đang chọn mục 1, dài 9 giây. Mục 3 chưa quét nên tạm lấy theo mục đang chọn.
    inputs.add("qc", 8, 9000);
    inputs.add_item("qc", 8, 1, 9000);
    inputs.add_item("qc", 8, 2, 4000);
    s.inputs = Some(inputs);
    s.play();
    s.run(60_000);
    s.saw(&[(0, "1"), (0, "1a"), (4000, "1b"), (13_000, "1c")]);
}

#[test]
fn waking_from_sleep_skips_commands_already_past() {
    let mut s = stage(&[
        (10, Continue, &[Some(5000), None]),
        (3600, Continue, &[None]),
    ]);
    s.play();
    // Máy ngủ một phút: chỉ nhận một nhịp muộn.
    s.now += 60_000;
    s.send(Event::Tick);
    s.saw(&[
        (0, "1"),
        (0, "1a"),
        (60_000, "bỏ 1b"),
        (60_000, "2"),
        (60_000, "bỏ 2a"),
    ]);
    assert_eq!(s.status().remaining, Some(3_550_000), "đồng hồ vẫn đúng");
}

#[test]
fn a_three_hour_show_does_not_drift() {
    let cues: Vec<CueSpec> = (0..360).map(|_| (30, Continue, &[None][..])).collect();
    let mut s = stage(&cues);
    s.play();
    s.run(4 * 3_600_000);
    assert_eq!(s.log.last().unwrap(), &(3 * 3_600_000, "hết".to_owned()));
}

fn input(key: &str) -> InputRef {
    InputRef {
        key: key.into(),
        ..Default::default()
    }
}

fn show_overlay(channel: u8, key: &str, active: bool, mode: OverlayMode) -> ShowOverlay {
    ShowOverlay {
        channel,
        input: input(key),
        active,
        mode,
    }
}

fn borrow(s: &mut Stage, cue: usize, channel: u8, key: Option<&str>) {
    let cue = Arc::make_mut(&mut s.plan.cues[cue]);
    let input = key.map(input);
    cue.overlays.push(CueOverlay { channel, input });
}

/// Logo ở kênh 1 nhường cue. Cue 2 mượn kênh 1 cho bảng tên và dùng thêm kênh 3.
fn stage_with_overlays() -> Stage {
    let mut s = stage(&[
        (5, Continue, &[None]),
        (5, WaitGo, &[None]),
        (5, Continue, &[None]),
    ]);
    s.plan.overlays.channels = vec![show_overlay(1, "logo", true, OverlayMode::YieldToCue)];
    borrow(&mut s, 1, 1, Some("tên"));
    borrow(&mut s, 1, 3, Some("tỷ số"));
    s
}

#[test]
fn a_cue_borrows_the_logo_channel_and_gives_it_back() {
    let mut s = stage_with_overlays();
    s.play();
    s.run(60_000);
    // Overlay bật trước lệnh của cue (BR-11), và giữ nguyên khi Chờ GO (BR-14).
    s.saw(&[
        (0, "1"),
        (0, "kênh 1 logo"),
        (0, "1a"),
        (5000, "2"),
        (5000, "kênh 1 tên"),
        (5000, "kênh 3 tỷ số"),
        (5000, "2a"),
    ]);
    assert_eq!(s.cue().0, State::Holding);
    s.go(None);
    s.run(60_000);
    s.saw(&[
        (60_000, "3"),
        (60_000, "kênh 1 logo"),
        (60_000, "tắt kênh 3"),
        (60_000, "3a"),
        (65_000, "tắt kênh 1"),
        (65_000, "hết"),
    ]);
}

#[test]
fn stopping_turns_off_both_levels() {
    // TC-05, BR-17.
    let mut s = stage_with_overlays();
    s.plan.overlays.channels[0].channel = 2;
    s.send(Event::Jump("2".into()));
    s.log.clear();
    s.send(Event::Stop);
    s.saw(&[
        (0, "hủy"),
        (0, "tắt kênh 1"),
        (0, "tắt kênh 2"),
        (0, "tắt kênh 3"),
        (0, "hết"),
    ]);
    s.send(Event::Stop);
    s.saw(&[]);
}

#[test]
fn jumping_never_touches_the_logo() {
    // TC-06, BR-18.
    let mut s = stage_with_overlays();
    s.play();
    s.log.clear();
    s.send(Event::Jump("3".into()));
    s.saw(&[(0, "hủy"), (0, "3"), (0, "3a")]);
    s.send(Event::Pause);
    s.send(Event::Play { from: None });
    s.saw(&[]);
}

#[test]
fn overlay_edits_apply_while_playing() {
    let mut s = stage_with_overlays();
    s.play();
    s.log.clear();
    s.plan.overlays.channels[0].input = input("logo mới");
    s.send(Event::Tick);
    s.plan.overlays.channels[0].active = false;
    s.send(Event::Tick);
    s.plan.overlays.channels[0].active = true;
    s.send(Event::Tick);
    s.saw(&[
        (0, "kênh 1 logo mới"),
        (0, "tắt kênh 1"),
        (0, "kênh 1 logo mới"),
    ]);
    // Tắt tự chuyển thì app không đụng tới overlay nữa, kể cả khi dừng.
    s.plan.overlays.auto = false;
    s.send(Event::Tick);
    s.send(Event::Stop);
    s.saw(&[(0, "hủy"), (0, "hết")]);
}

#[test]
fn overlays_that_may_not_have_arrived_are_sent_again_at_the_next_cue() {
    let mut s = stage_with_overlays();
    s.plan.cues[1] = s.plan.cues[0].clone();
    Arc::make_mut(&mut s.plan.cues[1]).id = "2".into();
    s.play();
    s.log.clear();
    s.engine.overlay_unsure(1);
    s.run(4000);
    s.saw(&[]);
    s.run(1000);
    s.saw(&[(5000, "2"), (5000, "kênh 1 logo"), (5000, "1a")]);
    // Nối lại: vMix vẫn đang hiện logo thì không gửi gì thêm.
    s.engine
        .check_overlays(|channel, input| (channel, &*input.key) == (1, "logo"));
    s.run(5000);
    s.saw(&[(10_000, "3"), (10_000, "3a")]);
    s.engine.check_overlays(|_, _| false);
    s.send(Event::Stop);
    s.saw(&[(10_000, "hủy"), (10_000, "tắt kênh 1"), (10_000, "hết")]);
}

#[test]
fn missing_inputs_never_put_a_name_on_the_wrong_picture() {
    let mut s = stage_with_overlays();
    let mut inputs = InputLengths::default();
    inputs.add("logo", 1, 0);
    inputs.add("tên", 2, 0);
    s.inputs = Some(inputs);
    // "tỷ số" không có trong vMix: chỉ kênh đó đứng yên, cue vẫn chạy.
    s.send(Event::Jump("2".into()));
    s.saw(&[(0, "2"), (0, "kênh 1 tên"), (0, "2a")]);
    // Lệnh của cue thiếu input: không đổi hình thì cũng không bật bảng tên.
    if let ItemBody::Vmix { input: slot, .. } =
        &mut Arc::make_mut(&mut s.plan.cues[1]).items[0].body
    {
        *slot = Some(input("mất"));
    }
    s.send(Event::Jump("2".into()));
    s.saw(&[(0, "hủy"), (0, "2"), (0, "kênh 1 logo")]);
}

#[test]
fn cues_passed_in_one_moment_do_not_flash_overlays() {
    let mut s = stage(&[(0, Continue, &[]), (0, Continue, &[]), (9, Continue, &[])]);
    borrow(&mut s, 0, 1, Some("a"));
    borrow(&mut s, 1, 1, Some("b"));
    borrow(&mut s, 2, 1, Some("c"));
    s.play();
    s.saw(&[(0, "1"), (0, "2"), (0, "3"), (0, "kênh 1 c")]);
}

/// Bấm loạn xạ: vMix luôn hiện đúng những gì cue hiện tại cần, không có lệnh thừa.
#[test]
fn any_sequence_ends_with_the_right_overlays() {
    let mut seed = 0x2026_1228_u64;
    let mut random = |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    for _ in 0..300 {
        let specs: Vec<CueSpec> = (0..5)
            .map(|_| {
                let after = [Continue, WaitGo, LoopUntilGo][random(3) as usize];
                (random(4) as u32, after, &[None][..])
            })
            .collect();
        let mut s = stage(&specs);
        for channel in 1..=3 {
            let mode = [OverlayMode::Always, OverlayMode::YieldToCue][random(2) as usize];
            let show = show_overlay(channel, "logo", random(2) == 0, mode);
            s.plan.overlays.channels.push(show);
            for cue in 0..5 {
                if random(3) == 0 {
                    let key = [None, Some("x"), Some("y")][random(3) as usize];
                    borrow(&mut s, cue, channel, key);
                }
            }
        }
        let mut vmix: [Option<String>; 9] = Default::default();
        for _ in 0..40 {
            match random(7) {
                0 => s.play(),
                1 => s.send(Event::Pause),
                2 if random(3) == 0 => s.send(Event::Stop),
                3 => s.send(Event::Jump((random(5) + 1).to_string())),
                4 => s.go(None),
                5 => {
                    let show = &mut s.plan.overlays.channels[random(3) as usize];
                    show.active ^= true;
                    s.send(Event::Tick);
                }
                _ => s.run(random(3000)),
            }
            for (_, line) in std::mem::take(&mut s.log) {
                let words: Vec<_> = line.split(' ').collect();
                let (channel, input) = match words[..] {
                    ["kênh", channel, input] => (channel, Some(input.to_owned())),
                    ["tắt", "kênh", channel] => (channel, None),
                    _ => continue,
                };
                let slot = &mut vmix[channel.parse::<usize>().unwrap()];
                assert_ne!(*slot, input, "lệnh thừa: {line}");
                *slot = input;
            }
            let cue = s.status().cue.map(|id| id.parse::<usize>().unwrap() - 1);
            for channel in 1..=8 {
                let wanted = cue
                    .and_then(|i| s.plan.overlay_during(&s.plan.cues[i], channel))
                    .map(|input| input.key.clone());
                assert_eq!(vmix[usize::from(channel)], wanted, "kênh {channel}");
            }
        }
    }
}

#[test]
fn shortening_the_running_cue_moves_on_from_now() {
    use AfterCue::*;
    let mut s = stage(&[
        (60, Continue, &[None]),
        (5, Continue, &[None]),
        (5, WaitGo, &[None]),
    ]);
    s.play();
    s.run(12_000);
    s.log.clear();
    Arc::make_mut(&mut s.plan.cues[0]).length = 1;
    s.send(Event::Replanned);
    // Cue 2 bắt đầu ngay lúc này và chạy đủ thời lượng, lệnh không bị coi là trễ.
    assert_eq!(s.log, [(12_000, "2".into()), (12_000, "2a".into())]);
    assert_eq!(s.status().remaining, Some(5000));
    s.run(5000);
    assert_eq!(s.log[2..], [(17_000, "3".into()), (17_000, "3a".into())]);

    // Đang tạm dừng thì chưa đi tiếp.
    let mut s = stage(&[(60, Continue, &[None]), (5, Continue, &[None])]);
    s.play();
    s.run(12_000);
    s.send(Event::Pause);
    Arc::make_mut(&mut s.plan.cues[0]).length = 1;
    s.send(Event::Replanned);
    assert_eq!(s.status().state, State::Paused);
}
