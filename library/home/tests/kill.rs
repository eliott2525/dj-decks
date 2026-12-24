//! Rule A2: kills a batch at random moments, again and again, until all songs are done.
//!
//! The test starts itself a second time as the program that is killed. `KILLS` sets how many batches it goes through.

mod common;

use common::{Fake, Short, folder, put, wav};
use decks_analyse::{Analyser, Answer};
use decks_home::Home;
use decks_types::{AudioId, Field, Grid, Key, What};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

const SONGS: u32 = 15;
const THREADS: usize = 4;

/// A number that is never the same twice, so that an answer that was made again shows.
fn unique() -> f64 {
    let time = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos() as u64;
    1.0 + ((time.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 12) as f64 / (1_u64 << 52) as f64) * 900.0
}

/// The program that is killed. It does nothing in a normal run of the tests.
#[test]
#[ignore = "only started by the other test"]
fn the_program_that_is_killed() {
    let Some(folder) = std::env::var_os("KILL_FOLDER") else { return };
    let folder = Path::new(&folder);
    let analyser = |name: &'static str| {
        let log = OpenOptions::new().create(true).append(true).open(folder.join(name)).unwrap();
        Fake::new(name, 1, move |track| {
            std::thread::sleep(Duration::from_millis(1 + (unique() as u64) % 5));
            let grid = Some(Grid { bpm: unique(), first: unique(), bar: true });
            (&log).write_all(b"x").unwrap();
            Ok(if name == "wave" {
                Answer::Wave(decks_wave::draw(track).to_bytes())
            } else {
                Answer::Grid { grid, beats_doubt: false, bar_doubt: false }
            })
        })
    };
    let (beats, more, wave) = (analyser("beats"), analyser("more"), analyser("wave"));
    let all: [&dyn Analyser; 3] = [&beats, &more, &wave];
    let mut home = Home::open(&folder.join("library")).unwrap();
    home.look(&folder.join("music")).unwrap();
    home.prepare(&all, THREADS, &AtomicBool::new(false), &mut |_, _, _| {}).unwrap();
}

/// The tempo and the waveform for each song and analyser.
type Answers = BTreeMap<(AudioId, String), (Option<f64>, Option<Vec<u8>>)>;

/// Every answer in the file, as it is there.
fn answers(folder: &Path) -> Answers {
    let db = rusqlite::Connection::open(folder.join("library/library.sqlite")).unwrap();
    let check: String = db.query_row("PRAGMA integrity_check", [], |row| row.get(0)).unwrap();
    assert_eq!(check, "ok");
    let home = Home::open(&folder.join("library")).unwrap();
    let mut rows = db.prepare("SELECT id, name, bpm FROM answers").unwrap();
    let rows = rows.query_map([], |row| Ok((AudioId(row.get(0)?), row.get::<_, String>(1)?, row.get(2)?))).unwrap();
    let with_wave = |(id, name, bpm): (AudioId, String, Option<f64>)| {
        let wave =
            if name == "wave" { Some(home.wave(id).unwrap().expect("a line without its waveform")) } else { None };
        ((id, name), (bpm, wave))
    };
    rows.map(Result::unwrap).map(with_wave).collect()
}

#[test]
fn a_batch_that_is_killed_loses_nothing() {
    let batches: usize = std::env::var("KILLS").ok().and_then(|text| text.parse().ok()).unwrap_or(1);
    let (mut kills, mut in_the_middle) = (0, 0);
    for batch in 0..batches {
        let folder = folder(&format!("kill-{batch}"));
        for number in 0..SONGS {
            put(&folder, &format!("music/{number}.wav"), &wav(number));
        }
        let open = || Home::open(&folder.join("library")).unwrap();
        let ids = open().look(&folder.join("music")).unwrap().new;
        let grid = Some(Grid { bpm: 128.1, first: 0.03, bar: true });
        let said = [What::Grid(grid), What::Key(Some(Key::new(2, true))), What::Grid(None), What::Found(Field::Grid)];
        let said: Vec<_> = (0..4).map(|n| open().correct(ids[n], said[n]).unwrap()).collect();

        let mut before = BTreeMap::new();
        let mut killed = 0;
        loop {
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "the_program_that_is_killed", "--ignored"])
                .env("KILL_FOLDER", &folder)
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            // Time enough for a few songs, and sometimes for none.
            std::thread::sleep(Duration::from_micros((unique() * 80.0) as u64));
            let finished = child.try_wait().unwrap().is_some_and(|status| status.success());
            // On Unix, this is SIGKILL: the program can't do anything about it.
            child.kill().unwrap();
            child.wait().unwrap();
            let now = answers(&folder);
            for (whose, answer) in &before {
                assert_eq!(now.get(whose), Some(answer), "an answer was lost or made again");
            }
            in_the_middle += usize::from(!finished && now.len() > before.len());
            before = now;
            killed += usize::from(!finished);
            // Rule A4: this test kills so fast that some songs are in progress three times in a row, and count as
            // failed. The owner asks for them again.
            let entries = open().entries().unwrap();
            if entries.iter().any(|entry| entry.missing.iter().any(|(_, why)| why.is_some())) {
                open().forget_failures().unwrap();
            } else if finished {
                break;
            }
        }
        kills += killed;
        assert_eq!(before.len(), 3 * SONGS as usize);
        // Each analyser wrote one letter for each answer. A kill can only cost the answers in progress.
        let asked: u64 = ["beats", "more", "wave"].map(|n| folder.join(n).metadata().unwrap().len()).iter().sum();
        let twice = asked as usize - before.len();
        // One in each thread, and those that wait to be saved.
        assert!(twice <= killed * (2 * THREADS + 1), "{twice} answers were made twice in {killed} kills");
        println!("batch {batch}: killed {killed} times, {twice} of {} answers were made twice", before.len());
        let home = open();
        let corrections: BTreeSet<_> = home.library().corrections.iter().map(|c| c.stamp.count).collect();
        assert_eq!(corrections, BTreeSet::from([1, 2, 3, 4]));
        for (id, said) in ids.iter().zip(&said) {
            assert_eq!(home.history(*id, said.what.field()).unwrap(), std::slice::from_ref(said));
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
    println!("{kills} kills in {batches} batches, {in_the_middle} of them after new answers were saved");
    assert!(in_the_middle > 0);
}
