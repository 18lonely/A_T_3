//! Ghi đè một file trong lúc chương trình khác đang đọc nó: trình diệt virus, phần mềm sao lưu, hoặc
//! chính người dùng mở xem.

use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use plan_store::write_atomic;

#[test]
fn a_file_being_read_can_still_be_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    write_atomic(&path, b"0").unwrap();
    let stop = Arc::<AtomicBool>::default();
    let readers: Vec<_> = (0..3)
        .map(|_| {
            let (path, stop) = (path.clone(), stop.clone());
            thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let _ = fs::read(&path);
                }
            })
        })
        .collect();
    let results: Vec<_> = (0..200)
        .map(|n: u32| write_atomic(&path, n.to_string().as_bytes()))
        .collect();
    stop.store(true, Ordering::Relaxed);
    for reader in readers {
        reader.join().unwrap();
    }
    let failed: Vec<_> = results.iter().filter_map(|r| r.as_ref().err()).collect();
    assert!(
        failed.is_empty(),
        "{} lần hỏng: {:?}",
        failed.len(),
        failed[0]
    );
    assert_eq!(fs::read(&path).unwrap(), b"199");
}
