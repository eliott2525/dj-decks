//! A stick that gets full in the middle of a write. It fills the whole disk, so it only runs when it is given a small
//! one: `LIBRARY_FULL_STICK=/some/mounted/image`.

use library_store::{Problem, corrections, made_up, shelves};
use library_types::{AudioId, Correction, Device, Field, What};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

/// Fills the disk, up to about this many bytes.
fn fill(stick: &Path, leave: usize) {
    let mut file = File::create(stick.join("FILLER")).unwrap();
    let mut length = 0;
    while file.write_all(&[7; 4096]).is_ok() {
        length += 4096;
    }
    // The last flush may say that the disk is full, which is what we want.
    let _ = file.sync_all();
    file.set_len(file.metadata().unwrap().len().min(length).saturating_sub(leave as u64)).unwrap();
    file.sync_all().unwrap();
}

#[test]
fn a_full_stick_keeps_what_it_has() {
    let Some(stick) = std::env::var_os("LIBRARY_FULL_STICK") else { return };
    let stick = Path::new(&stick);
    for shelf in shelves().into_iter().take(2) {
        // How much room is left, from nothing to enough for one copy.
        let mut failed = 0;
        for leave in [0, 4_096, 20_000, 60_000, 100_000, 200_000, 400_000, 4_000_000] {
            let _ = fs::remove_dir_all(stick.join("DECKS"));
            let _ = fs::remove_file(stick.join("FILLER"));
            let small = made_up::library(1, 100);
            shelf.publish(stick, &small).unwrap();
            let said = |count| Correction { id: AudioId([3; 16]), what: What::Found(Field::Key), count, by: Device(5) };
            corrections::add(stick, &said(1)).unwrap();
            fill(stick, leave);

            let large = made_up::library(2, 1_000);
            for _ in 0..4 {
                let done = shelf.publish(stick, &large);
                let now = shelf.read(stick).unwrap();
                match done {
                    Ok(()) => assert_eq!((now.library, now.older), (large.clone(), false)),
                    Err(problem) => {
                        assert!(matches!(problem, Problem::Stick(_)), "{problem:?}");
                        assert!(now.library == small || now.library == large);
                        failed += 1;
                    }
                }
            }
            // Corrections until nothing fits any more. Those that said `Ok` are there, and the others may be.
            let mut safe = vec![said(1)];
            for count in 2..400 {
                let done = corrections::add(stick, &said(count));
                let now = corrections::read(stick).unwrap();
                assert_eq!(now.damaged, 0);
                assert!(safe.iter().all(|correction| now.all.contains(correction)));
                match done {
                    Ok(()) => safe.push(said(count)),
                    Err(problem) => assert!(matches!(problem, Problem::Stick(_)), "{problem:?}"),
                }
            }
            println!("{}, {leave} bytes left: {} of 399 corrections fit", shelf.name(), safe.len());

            // With room again, all goes on.
            fs::remove_file(stick.join("FILLER")).unwrap();
            shelf.publish(stick, &large).unwrap();
            assert_eq!(shelf.read(stick).unwrap().library, large);
            corrections::add(stick, &said(1_000)).unwrap();
            assert!(corrections::read(stick).unwrap().all.contains(&said(1_000)));
        }
        println!("{}: {failed} of 32 times, the library didn't fit", shelf.name());
        assert!(failed > 0);
    }
}
