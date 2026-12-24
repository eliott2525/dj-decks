//! A stick that gets full in the middle of a write. It fills the whole disk, so it only runs when it is given a small
//! one: `LIBRARY_FULL_STICK=/some/mounted/image`.

use decks_store::{Load, Problem, Ready, check, corrections, made_up, publish, read};
use decks_types::{AudioId, Correction, Device, Field, Stamp, What};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

static TURN: Mutex<()> = Mutex::new(());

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
    let _turn = TURN.lock().unwrap_or_else(|err| err.into_inner());
    let stick = Path::new(&stick);
    // Each write as after a new repair.
    let ready = || Ready::test_folder(stick).unwrap();
    // How much room is left, from nothing to enough for one copy.
    let mut failed = 0;
    for leave in [0, 4_096, 20_000, 60_000, 100_000, 200_000, 400_000, 4_000_000] {
        let _ = fs::remove_dir_all(stick.join("DECKS"));
        let _ = fs::remove_file(stick.join("FILLER"));
        let small = made_up::library(1, 100);
        publish(&ready(), &small).unwrap();
        let said = |count| Correction {
            id: AudioId([3; 16]),
            what: What::Found(Field::Key),
            stamp: Stamp { count, by: Device(5) },
            replaces: Vec::new(),
            decoder: 1,
        };
        corrections::add(&ready(), &said(1)).unwrap();
        fill(stick, leave);

        let large = made_up::library(2, 1_000);
        for _ in 0..4 {
            let done = publish(&ready(), &large);
            let now = read(stick).unwrap();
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
            let done = corrections::add(&ready(), &said(count));
            let now = corrections::read(stick).unwrap();
            assert_eq!(now.damaged, 0);
            assert!(safe.iter().all(|correction| now.all.contains(correction)));
            match done {
                Ok(()) => safe.push(said(count)),
                Err(problem) => assert!(matches!(problem, Problem::Stick(_)), "{problem:?}"),
            }
        }
        println!("{leave} bytes left: {} of 399 corrections fit", safe.len());

        // With room again, all goes on.
        fs::remove_file(stick.join("FILLER")).unwrap();
        publish(&ready(), &large).unwrap();
        assert_eq!(read(stick).unwrap().library, large);
        corrections::add(&ready(), &said(1_000)).unwrap();
        assert!(corrections::read(stick).unwrap().all.contains(&said(1_000)));
    }
    println!("{failed} of 32 times, the library didn't fit");
    assert!(failed > 0);
}

/// Rule S10 on a real disk that is too small for all songs: some fit, it says how much is missing, and other songs can
/// take their place.
#[test]
fn a_fill_that_doesnt_fit() {
    let Some(stick) = std::env::var_os("LIBRARY_FULL_STICK") else { return };
    // The disk is full of the other test at times, so this one waits for its turn.
    let _turn = TURN.lock().unwrap_or_else(|err| err.into_inner());
    let stick = Path::new(&stick);
    let _ = fs::remove_dir_all(stick.join("DECKS"));
    let _ = fs::remove_file(stick.join("FILLER"));
    let mac = Path::new(env!("CARGO_TARGET_TMPDIR")).join("full mac");
    fs::create_dir_all(&mac).unwrap();
    let all = made_up::library(5, 40);
    let files: Vec<_> = (0..40).map(|number| mac.join(format!("{number}.mp3"))).collect();
    for (number, file) in files.iter().enumerate() {
        fs::write(file, vec![number as u8; 1_500_000 + 1000 * number]).unwrap();
    }
    let fill = |from: usize, to: usize| {
        let mut library = decks_types::Library { songs: all.songs[from..to].to_vec(), ..Default::default() };
        library.songs.iter_mut().for_each(|song| (song.place, song.size) = (String::new(), 0));
        let load = Load { library, files: files[from..to].to_vec(), wave: &|_| None, still: &|_, _| true, last: 0 };
        let stop = AtomicBool::new(false);
        let filled = decks_store::fill(&Ready::test_folder(stick).unwrap(), &load, &stop, &mut |_| {}).unwrap();
        let checked = check(stick, true, &stop, &mut |_, _| {}).unwrap();
        assert!(checked.is_good() && checked.read.library == filled.library, "{checked:?}");
        filled
    };
    let first = fill(0, 40);
    let there = first.library.songs.len();
    assert!(there > 5 && first.failed.len() == 40 - there && first.missing > 0, "{there}");
    println!("{there} of 40 songs fit, and {} bytes are missing", first.missing);
    // All new songs, which only fit when the old ones go.
    let second = fill(40 - there + 2, 40);
    assert_eq!((second.library.songs.len(), second.missing), (there - 2, 0));
    let _ = fs::remove_dir_all(stick.join("DECKS"));
    let _ = fs::remove_dir_all(mac);
}
