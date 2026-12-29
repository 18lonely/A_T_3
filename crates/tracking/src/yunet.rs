//! Tìm khuôn mặt bằng mô hình YuNet, chạy trên CPU bằng `rten`.
//!
//! YuNet chỉ cho biết có khuôn mặt ở đâu và năm điểm mắt, mũi, miệng. Nó không tạo ra gì để nhận dạng
//! là ai, và app cũng bỏ luôn năm điểm đó.
//!
//! Cách đọc kết quả theo mã nguồn công khai của OpenCV, `modules/objdetect/src/face_detect.cpp`.

use std::sync::Arc;

use rten::{Model, NodeId, RunOptions, ThreadPool, Value};
use rten_tensor::{NdTensor, Tensor, prelude::*};

use crate::{Detector, Face, Frame, HEIGHT, WIDTH};

/// Chiều cao phải chia hết cho 32, phần thừa ở dưới để đen.
const PADDED: usize = (HEIGHT as usize).next_multiple_of(32);
const STRIDES: [usize; 3] = [8, 16, 32];
/// Chắc chừng này thì mới coi là khuôn mặt.
const SURE: f32 = 0.7;
/// Hai khung chồng nhau quá mức này là cùng một khuôn mặt.
const OVERLAP: f32 = 0.3;

/// Mô hình của OpenCV Zoo, giấy phép MIT, xem `model/LICENSE-YuNet.txt`.
const MODEL: &[u8] = include_bytes!("../model/face_detection_yunet_2026may.onnx");

pub struct YuNet {
    model: Model,
    input: NodeId,
    /// `cls`, `obj`, `bbox` của từng bước 8, 16, 32.
    outputs: [NodeId; 9],
    /// Chỉ dùng một luồng, để phần phát không bao giờ thiếu CPU.
    threads: Arc<ThreadPool>,
}

impl YuNet {
    /// Mô hình nằm sẵn trong app.
    pub fn built_in() -> Self {
        Self::new(MODEL).expect("mô hình đi kèm luôn đọc được")
    }

    /// `None` nếu không phải đúng mô hình này.
    fn new(model: &[u8]) -> Option<Self> {
        let model = Model::load(model.to_vec()).ok()?;
        let input = *model.input_ids().first()?;
        let mut outputs = Vec::new();
        for name in ["cls", "obj", "bbox"] {
            for stride in STRIDES {
                outputs.push(model.find_node(&format!("{name}_{stride}"))?);
            }
        }
        Some(Self {
            model,
            input,
            outputs: outputs.try_into().ok()?,
            threads: Arc::new(ThreadPool::with_num_threads(1)),
        })
    }

    fn run(&self, frame: &Frame) -> Option<Vec<Face>> {
        let input = NdTensor::from_data([1, 3, PADDED, WIDTH as usize], planes(frame));
        let options = RunOptions::default().with_thread_pool(Some(self.threads.clone()));
        let results = self
            .model
            .run_n(
                vec![(self.input, input.view().into())],
                self.outputs,
                Some(options),
            )
            .ok()?;
        let mut lists = Vec::new();
        for value in results {
            lists.push(numbers(value)?);
        }
        let mut found = Vec::new();
        for (index, stride) in STRIDES.into_iter().enumerate() {
            let [sure, object, place] = [0, 3, 6].map(|part| lists[part + index].as_slice());
            read(stride, sure, object, place, &mut found)?;
        }
        Some(merge(found))
    }
}

impl Detector for YuNet {
    fn detect(&mut self, frame: &Frame) -> Vec<Face> {
        // Mô hình đã chạy được một lần thì cỡ hình không đổi nữa, nên không có lý do gì hỏng.
        self.run(frame)
            .expect("mô hình không chạy được với cỡ hình này")
    }
}

/// Ba lớp lam, lục, đỏ, giá trị 0–255.
fn planes(frame: &Frame) -> Vec<f32> {
    let size = PADDED * WIDTH as usize;
    let mut planes = vec![0.0; 3 * size];
    let (pixels, _) = frame.pixels().as_chunks::<3>();
    for (at, [red, green, blue]) in pixels.iter().enumerate() {
        planes[at] = f32::from(*blue);
        planes[size + at] = f32::from(*green);
        planes[2 * size + at] = f32::from(*red);
    }
    planes
}

fn numbers(value: Value) -> Option<Vec<f32>> {
    let tensor: Tensor<f32> = value.try_into().ok()?;
    Some(tensor.to_vec())
}

/// Khuôn mặt tính bằng điểm ảnh: trái, trên, rộng, cao, và độ chắc.
type Found = ([f32; 4], f32);

/// Đọc một lưới. Mỗi ô có một khuôn mặt có thể có. `None` nếu số lượng không khớp.
fn read(
    stride: usize,
    sure: &[f32],
    object: &[f32],
    place: &[f32],
    found: &mut Vec<Found>,
) -> Option<()> {
    let columns = WIDTH as usize / stride;
    let cells = columns * PADDED / stride;
    let (places, rest) = place.as_chunks::<4>();
    if [sure.len(), object.len(), places.len()] != [cells; 3] || !rest.is_empty() {
        return None;
    }
    let step = stride as f32;
    for (at, [x, y, width, height]) in places.iter().enumerate() {
        let score = (sure[at].clamp(0.0, 1.0) * object[at].clamp(0.0, 1.0)).sqrt();
        if score < SURE {
            continue;
        }
        let x = ((at % columns) as f32 + x) * step;
        let y = ((at / columns) as f32 + y) * step;
        let (width, height) = (width.exp() * step, height.exp() * step);
        if [x, y, width, height].iter().all(|v| v.is_finite()) {
            found.push(([x - width / 2.0, y - height / 2.0, width, height], score));
        }
    }
    Some(())
}

/// Nhiều ô cùng thấy một khuôn mặt thì giữ ô chắc nhất.
fn merge(mut found: Vec<Found>) -> Vec<Face> {
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut kept: Vec<[f32; 4]> = Vec::new();
    for (place, _) in found {
        if kept.iter().all(|other| overlap(other, &place) < OVERLAP) {
            kept.push(place);
        }
    }
    let faces = kept.into_iter().map(|[x, y, width, height]| Face {
        x: (x + width / 2.0) / WIDTH as f32,
        y: (y + height / 2.0) / HEIGHT as f32,
        width: width / WIDTH as f32,
        height: height / HEIGHT as f32,
    });
    faces.collect()
}

fn overlap(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let side = |axis: usize| {
        let end = (a[axis] + a[axis + 2]).min(b[axis] + b[axis + 2]);
        (end - a[axis].max(b[axis])).max(0.0)
    };
    let both = side(0) * side(1);
    both / (a[2] * a[3] + b[2] * b[3] - both).max(f32::EPSILON)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_grid_the_way_opencv_does() {
        let cells = 20 * 12;
        let (mut sure, mut object) = (vec![0.0; cells], vec![1.0; cells]);
        let mut place = vec![0.0; cells * 4];
        // Ô cột 10, hàng 5 và ô bên cạnh cùng thấy một khuôn mặt 64×80 có tâm ở (168, 90).
        for (column, score) in [(10, 0.9), (11, 0.8)] {
            let at = 5 * 20 + column;
            sure[at] = score;
            let size = [(64.0f32 / 16.0).ln(), (80.0f32 / 16.0).ln()];
            let own = [
                168.0 / 16.0 - column as f32,
                90.0 / 16.0 - 5.0,
                size[0],
                size[1],
            ];
            place[at * 4..at * 4 + 4].copy_from_slice(&own);
        }
        // Khuôn mặt thứ hai ở xa, và một ô không chắc.
        (sure[21], sure[60]) = (2.0, 0.4);
        object[60] = 0.9;
        let mut found = Vec::new();
        read(16, &sure, &object, &place, &mut found).unwrap();
        assert_eq!(found.len(), 3);
        let faces = merge(found);
        assert_eq!(faces.len(), 2);
        // Độ chắc quá 1 vẫn chỉ tính là 1.
        assert!((faces[0].x - 16.0 / 320.0).abs() < 1e-4);
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(near(faces[1].x, 168.0 / 320.0) && near(faces[1].y, 0.5));
        assert!(near(faces[1].width, 0.2) && near(faces[1].height, 80.0 / 180.0));
        assert!(read(8, &sure, &object, &place, &mut Vec::new()).is_none());
    }

    #[test]
    fn colours_go_in_blue_first_and_the_padding_is_black() {
        let mut pixels = vec![0; 320 * 180 * 3];
        pixels[..3].copy_from_slice(&[10, 20, 30]);
        let planes = planes(&Frame::raw(pixels).unwrap());
        let size = 320 * 192;
        assert_eq!(planes.len(), 3 * size);
        assert_eq!(
            [planes[0], planes[size], planes[2 * size]],
            [30.0, 20.0, 10.0]
        );
    }

    #[test]
    fn a_wrong_file_is_refused() {
        assert!(YuNet::new(b"version https://git-lfs.github.com/spec/v1").is_none());
    }
}
