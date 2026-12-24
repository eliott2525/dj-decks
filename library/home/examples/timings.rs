//! How long the library on the Mac takes, with many made-up songs:
//!
//! ```sh
//! cargo run --release -p decks-home --example timings -- FOLDER 50000
//! ```
//!
//! FOLDER must not exist yet. The songs are real files of some hundred bytes.

use decks_home::Home;
use decks_types::{AudioId, Correction, Device, Field, Grid, Stamp, What};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

fn main() {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let [folder, count] = &all[..] else { panic!("which folder, and how many songs?") };
    let (folder, count): (&Path, u32) = (folder.as_ref(), count.parse().expect("how many songs?"));
    assert!(!folder.exists(), "{} is there already", folder.display());
    let music = folder.join("music");
    for number in 0..count {
        let place = music.join(format!("Artist {}/Album {}", number / 200, number / 20 % 10));
        std::fs::create_dir_all(&place).unwrap();
        std::fs::write(place.join(format!("{number} Song.wav")), wav(number)).unwrap();
    }
    let library = folder.join("library");
    let mut home = time("open a new one", || Home::open(&library).unwrap());
    let look = |home: &mut Home| home.scan(&music, false, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
    let ids = time("look for the first time", || look(&mut home)).new;
    assert_eq!(ids.len(), count as usize);
    // Until now the files are so new that nobody trusts their times.
    std::thread::sleep(Duration::from_millis(3100));
    time("look when all are read again", || look(&mut home));
    for _ in 0..3 {
        time("look when nothing changed", || look(&mut home));
    }

    // An answer of each kind for each song, and a correction for each tenth.
    answers(&library);
    let corrections: Vec<Correction> = ids.iter().step_by(10).zip(1..).map(|(id, count)| said(*id, count)).collect();
    time("take over corrections", || home.take(&corrections).unwrap());
    time("correct", || home.correct(ids[1], What::Key(None)).unwrap());
    time("correct", || home.correct(ids[2], What::Key(None)).unwrap());
    drop(home);
    // The backup of today was made by a look, when the library was almost empty.
    std::fs::remove_dir_all(library.join("backups")).unwrap();
    let mut home = Home::open(&library).unwrap();
    assert!(time("backup", || home.backup_if_due().unwrap()).is_some());
    drop(home);
    for _ in 0..3 {
        let home = time("open", || Home::open(&library).unwrap());
        let entries = time("entries", || home.entries().unwrap());
        assert!(entries.len() == ids.len() && entries.iter().all(|entry| entry.missing.is_empty()));
        let pack = time("pack", || home.pack(None).unwrap());
        assert_eq!((pack.files.len(), pack.library.corrections.len()), (ids.len(), corrections.len() + 2));
        time("playlists", || home.playlists().unwrap());
        time("history", || home.history(ids[0], Field::Grid).unwrap());
    }
    let size = std::fs::metadata(library.join("library.sqlite")).unwrap().len();
    println!("{:>34}: {:.1} MB", "the file", size as f64 / 1e6);
}

fn time<T>(what: &str, run: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = run();
    println!("{what:>34}: {:.1} ms", start.elapsed().as_secs_f64() * 1e3);
    result
}

/// Written straight into the files. `prepare` waits for the disk after each answer, and that isn't what we measure.
fn answers(library: &Path) {
    let db = rusqlite::Connection::open(library.join("library.sqlite")).unwrap();
    db.execute("ATTACH ? AS w", [library.join("waves.sqlite").to_str().unwrap()]).unwrap();
    db.execute_batch(
        "BEGIN;
         INSERT INTO answers SELECT id, 'beats', 1, 1, 'grid', 0, 1, 120.5, 0.1, 1, NULL, NULL FROM songs;
         INSERT INTO answers SELECT id, 'key', 1, 1, 'key', 0, 0, NULL, NULL, NULL, 5, 1 FROM songs;
         INSERT INTO answers SELECT id, 'wave', 1, 1, 'wave', 0, 0, NULL, NULL, NULL, NULL, NULL FROM songs;
         INSERT INTO w.waves SELECT id, 1, 1, 0, x'00' FROM songs;
         COMMIT",
    )
    .unwrap();
}

fn said(id: AudioId, count: u64) -> Correction {
    let what = What::Grid(Some(Grid { bpm: 128.0, first: 0.2, bar: true }));
    Correction { id, what, stamp: Stamp { count, by: Device(7) }, replaces: Vec::new(), decoder: 1 }
}

/// A mono WAV with 100 frames. Each number gives another sound.
fn wav(number: u32) -> Vec<u8> {
    let sound = (0..100_u32).map(|n| (n.wrapping_mul(number.wrapping_mul(2_654_435_761) | 1) >> 16) as u16);
    let data: Vec<u8> = number.to_le_bytes().into_iter().chain(sound.flat_map(u16::to_le_bytes)).collect();
    let mut file = b"RIFF".to_vec();
    file.extend((36 + data.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(44_100_u32.to_le_bytes());
    file.extend(88_200_u32.to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    file
}
