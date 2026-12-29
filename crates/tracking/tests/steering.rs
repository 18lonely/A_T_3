//! Lái một camera mô phỏng: camera quay thì khuôn mặt trong hình dịch theo, có độ trễ, nhiễu, nấc tốc
//! độ của VISCA và nhiều mức zoom. Không dùng đồng hồ thật nên chạy tức thì.

use std::time::{Duration, Instant};

use tracking::{Air, Face, OnAir, Shot, Tracker};

/// Góc của người theo thời gian, theo phần của góc nhìn.
type Walk = fn(f32) -> f32;
/// Mỗi bước mô phỏng dài 10 ms.
const TICK: f32 = 0.01;

#[derive(Clone, Copy)]
struct Scene {
    /// Góc nhìn ngang, độ. Nhỏ là zoom gần.
    view: f32,
    /// Tốc độ quay cao nhất, độ mỗi giây.
    top: f32,
    /// Camera thật quay chậm hơn hẳn ở các nấc thấp. 1 là tỷ lệ thẳng.
    curve: f32,
    /// Từ lúc ra lệnh tới lúc camera bắt đầu quay, và từ lúc chụp tới lúc app có hình.
    delay: [f32; 2],
    noise: f32,
    /// Cứ chừng này khung thì mất một khung. 0 là không mất.
    drop: u32,
    walk: Walk,
    on_air: Air,
}

const ROOM: Scene = Scene {
    view: 60.0,
    top: 100.0,
    curve: 1.0,
    delay: [0.05, 0.15],
    noise: 0.006,
    drop: 0,
    walk: |_| 0.35,
    on_air: Air::On,
};

#[derive(Debug, Default)]
struct Run {
    /// Độ lệch thật của khuôn mặt sau 6 giây đầu: lớn nhất, và trung bình.
    worst: f32,
    mean: f32,
    /// Tốc độ và gia tốc lớn nhất đã ra lệnh, theo phần tốc độ cao nhất.
    fastest: f32,
    hardest: f32,
    /// Số lần đổi chiều quay trong nửa sau.
    turns: u32,
    /// Phần thời gian camera còn quay trong nửa sau.
    busy: f32,
    /// Lúc đầu tiên mặt vào trong một phần mười khung.
    reached: f32,
}

fn run(scene: Scene, seconds: f32) -> Run {
    let start = Instant::now();
    let at = |t: f32| start + Duration::from_secs_f32(t);
    let mut tracker = Tracker::new(OnAir::Gentle, true, false, start);
    let steps = (seconds / TICK) as usize;
    let (mut camera, mut speed) = (0.0f32, 0.0f32);
    // Những gì đã xảy ra, để hình và lệnh tới muộn.
    let mut poses: Vec<f32> = Vec::new();
    let mut orders: Vec<f32> = Vec::new();
    let mut ordered = 0.0f32;
    let mut raw = 0.0f32;
    let mut seed = 7u32;
    let mut noise = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1 << 23) as f32 - 1.0
    };
    let mut result = Run {
        reached: f32::INFINITY,
        ..Run::default()
    };
    let (mut sum, mut count, mut side, mut moving) = (0.0, 0, 0.0f32, 0);
    let late = |list: &[f32], by: f32| {
        let back = (by / TICK) as usize;
        list.len().checked_sub(back + 1).map_or(0.0, |i| list[i])
    };
    let lost = |frame: u32| scene.drop != 0 && frame % scene.drop == 1;
    let shot = |at: Instant| Shot {
        at,
        oldest: at - Duration::from_millis(100),
        still: None,
    };
    let place = |t: f32, camera: f32| (scene.walk)(t) - camera / scene.view;
    for step in 0..steps {
        let t = step as f32 * TICK;
        // Động cơ cần khoảng 80 ms để theo kịp.
        let wanted = late(&orders, scene.delay[0]);
        let wanted = wanted.abs().powf(scene.curve).copysign(wanted);
        speed += (wanted - speed) * (TICK / 0.08);
        camera += speed * scene.top * TICK;
        poses.push(camera);

        let frame = (step / 20) as u32;
        if step % 20 == 0 && !lost(frame) {
            let seen = place((t - scene.delay[1]).max(0.0), late(&poses, scene.delay[1]));
            let x = 0.5 + seen + noise() * scene.noise;
            let face = Face {
                x,
                y: 0.5 + noise() * scene.noise,
                width: 0.1,
                height: 0.3,
            };
            let faces: &[Face] = if (0.0..1.0).contains(&x) {
                &[face]
            } else {
                &[]
            };
            tracker.look(faces, shot(at(t)), at(t));
        }
        // Khung ở giữa hai lần tìm mặt.
        if step % 20 == 10 && !lost(frame) {
            tracker.glance(shot(at(t)), at(t));
        }
        if step % 5 == 0 {
            let next = tracker.tick(scene.on_air, at(t)).speed[0];
            result.fastest = result.fastest.max(next.abs());
            result.hardest = result.hardest.max((next - raw).abs() / 0.05);
            raw = next;
            ordered = match next {
                0.0 => 0.0,
                v => (v.abs() * 24.0).round().clamp(1.0, 24.0).copysign(v) / 24.0,
            };
        }
        orders.push(ordered);

        let off = place(t, camera).abs();
        if off < 0.1 {
            result.reached = result.reached.min(t);
        }
        if t > 6.0 {
            result.worst = result.worst.max(off);
            sum += off;
            count += 1;
        }
        if t > seconds / 2.0 && ordered != 0.0 {
            moving += 1;
            if side * ordered < 0.0 {
                result.turns += 1;
            }
            side = ordered;
        }
    }
    result.mean = sum / count as f32;
    result.busy = moving as f32 / (steps as f32 / 2.0);
    result
}

#[test]
fn a_still_person_is_centred_without_hunting_at_every_zoom() {
    for view in [70.0, 60.0, 40.0, 25.0, 15.0, 8.0, 5.0] {
        for late in [0.05, 0.15, 0.3, 0.5] {
            if (view, late) == (5.0, 0.5) {
                // Nấc chậm nhất cũng đưa mặt ra khỏi hình trước khi app kịp thấy. Giới hạn đã biết.
                continue;
            }
            for curve in [1.0, 1.7] {
                let scene = Scene {
                    view,
                    curve,
                    delay: [0.05, late],
                    ..ROOM
                };
                let run = run(scene, 40.0);
                println!("góc {view}°, hình trễ {late} s, {curve}: {run:.3?}");
                // Đứng yên hẳn sau khi đã vào giữa, không quay qua quay lại.
                assert_eq!((run.turns, run.busy), (0, 0.0));
                assert!(run.fastest <= 0.3 && run.reached < 6.0);
                assert!(run.worst < 0.13);
                // Giới hạn là 0,5 mỗi giây. Nấc cuối trước khi đứng hẳn ngắn hơn một nấc VISCA.
                assert!(run.hardest <= 1.0, "{}", run.hardest);
            }
        }
    }
}

/// Người đi lại, và cứ chín khung mất một khung.
#[test]
fn a_walking_person_stays_in_the_picture() {
    let walks: [(&str, Walk); 5] = [
        ("nhanh", |t| 0.42 * (t * 0.449).sin()),
        ("đứng rồi đi nhanh", |t| {
            if t < 5.0 {
                0.0
            } else {
                0.42 * ((t - 5.0) * 0.449).sin()
            }
        }),
        ("đi đều", |t| 0.2 + 0.08 * t),
        ("qua lại", |t| 0.5 * (t * 0.3).sin()),
        ("đi rồi đứng", |t| if t < 8.0 { 0.1 * t } else { 0.8 }),
    ];
    for (name, walk) in walks {
        for view in [60.0, 25.0, 10.0] {
            for curve in [1.0, 1.7] {
                let scene = Scene {
                    view,
                    walk,
                    curve,
                    drop: 9,
                    ..ROOM
                };
                let run = run(scene, 30.0);
                println!("{name}, góc {view}°, {curve}: {run:.3?}");
                // Người đi nhanh gấp rưỡi thì được lệch thêm và có thể nhích lại một lần.
                let fast = u32::from(name.contains("nhanh"));
                assert!(run.worst < 0.42 && run.mean < 0.21 && run.turns <= 2 + fast);
                assert!(run.fastest <= 0.3);
            }
        }
    }
}
