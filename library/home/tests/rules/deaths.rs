//! Rule A4: songs that were worked on when the program died. The test starts itself again as the program that dies.

use crate::common::{Fake, Short, folder, prepare, put, wav};
use decks_analyse::{Analyser, Answer};
use decks_home::{Home, Report};
use decks_types::{AudioId, Grid};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Each song has another length, so that an analyser knows which one it is.
const LENGTH: u64 = 1000;

fn filled(name: &str, songs: u32) -> (PathBuf, Vec<AudioId>) {
    let folder = folder(name);
    for number in 0..songs {
        put(&folder, &format!("music/{number:02}.wav"), &wav(number)[..44 + 2 * (LENGTH as usize + number as usize)]);
    }
    let ids = Home::open(&folder.join("library")).unwrap().look(&folder.join("music")).unwrap().new;
    assert_eq!(ids.len(), songs as usize);
    (folder, ids)
}

fn grid() -> Answer {
    Answer::Grid { grid: Some(Grid { bpm: 120.0, first: 0.1, bar: true }), beats_doubt: false, bar_doubt: false }
}

/// The program that dies. `DEADLY` has the numbers of the songs that end the whole process, and `HANG` the number of one
/// that takes forever.
#[test]
#[ignore = "only started by the other tests"]
fn the_program_that_dies() {
    let Some(folder) = std::env::var_os("DEATH_FOLDER") else { return };
    let folder = Path::new(&folder);
    let number =
        |name: &str| std::env::var(name).unwrap_or_default().split(',').filter_map(|n| n.parse().ok()).collect();
    let (deadly, hang): (Vec<u64>, Vec<u64>) = (number("DEADLY"), number("HANG"));
    let begun = OpenOptions::new().create(true).append(true).open(folder.join("begun")).unwrap();
    let beats = Fake::new("beats", 1, move |track| {
        let song = track.len().unwrap() - LENGTH;
        // In one piece: `writeln!` writes the end of the line alone, and then two songs can be in one line.
        (&begun).write_all(format!("{song}\n").as_bytes()).unwrap();
        // The others are in progress too when it dies.
        std::thread::sleep(Duration::from_millis(30));
        if deadly.contains(&song) {
            std::process::abort();
        }
        while hang.contains(&song) {
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(grid())
    });
    let mut home = Home::open(&folder.join("library")).unwrap();
    let report = home.prepare(&[&beats, &Fake::key(1, 3)], 4, &AtomicBool::new(false), &mut |_, _, _| {}).unwrap();
    assert!(!report.stopped);
}

fn command(folder: &Path, name: &str, songs: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "deaths::the_program_that_dies", "--ignored"])
        .env("DEATH_FOLDER", folder)
        .env(name, songs);
    command.stdout(Stdio::null()).stderr(Stdio::null());
    command
}

/// The songs that began, in order, since the last time.
fn begun(folder: &Path) -> Vec<u32> {
    let text = std::fs::read_to_string(folder.join("begun")).unwrap_or_default();
    let _ = std::fs::remove_file(folder.join("begun"));
    text.lines().map(|line| line.parse().unwrap()).collect()
}

/// Kills the program when it works on this song.
fn kill_at(folder: &Path, song: u32) {
    let _ = begun(folder);
    let mut child = command(folder, "HANG", &song.to_string()).spawn().unwrap();
    let log = || std::fs::read_to_string(folder.join("begun")).unwrap_or_default();
    let start = Instant::now();
    while !log().lines().any(|line| line == song.to_string()) {
        assert!(child.try_wait().unwrap().is_none(), "it ended before song {song}");
        if start.elapsed() > Duration::from_secs(60) {
            child.kill().unwrap();
            panic!("song {song} never began: {:?}", log());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    child.kill().unwrap();
    child.wait().unwrap();
}

fn now(folder: &Path) -> Report {
    prepare(&mut Home::open(&folder.join("library")).unwrap(), &[&Fake::beats(1, 120.0), &Fake::key(1, 3)])
}

#[test]
fn a_song_that_ends_the_program_fails_after_three_deaths() {
    let (folder, ids) = filled("deadly", 12);
    let mut runs = Vec::new();
    while !command(&folder, "DEADLY", "5").status().unwrap().success() {
        runs.push(begun(&folder));
        assert!(runs.len() < 10, "{runs:?}");
    }
    assert_eq!(runs.len(), 3, "{runs:?}");
    // In the second run, everybody who was beside it runs after the others, and alone.
    let suspects = &runs[0][runs[0].len() - 4..];
    assert!(suspects.contains(&5));
    let normal = runs[1].iter().position(|song| suspects.contains(song)).unwrap();
    assert!(runs[1][normal..].iter().all(|song| suspects.contains(song)), "{runs:?}");
    assert_eq!(runs[1].last(), Some(&5), "nobody ran beside it: {runs:?}");
    assert_eq!(runs[2], [5], "{runs:?}");

    let mut home = Home::open(&folder.join("library")).unwrap();
    for (number, entry) in home.entries().unwrap().iter().enumerate() {
        assert_eq!(entry.song.id, ids[number]);
        if number == 5 {
            let [(beats, Some(why)), (key, Some(_)), (wave, None)] = &entry.missing[..] else { panic!("{entry:?}") };
            assert_eq!([beats, key, wave], ["beats", "key", "wave"]);
            assert!(why.contains("3 times"), "{why}");
        } else {
            assert_eq!(entry.missing, [("wave".to_string(), None)], "song {number}");
        }
    }
    // It counts as failed like any other one: not tried again, until the owner asks or the analyser is a better one.
    let (beats, key) = (Fake::beats(1, 120.0), Fake::key(1, 3));
    assert_eq!(prepare(&mut home, &[&beats, &key]).done, []);
    assert_eq!(beats.asked(), 0);
    assert_eq!(prepare(&mut home, &[&Fake::beats(2, 120.0), &key]).done.len(), 12);
    home.forget_failures().unwrap();
    assert_eq!(prepare(&mut home, &[&key]).done, [(ids[5], "key".into())]);
}

/// Several deadly songs beside each other don't save each other by turns, and nobody else suffers.
#[test]
fn several_deadly_songs_all_fail_in_the_end() {
    let (folder, _) = filled("deadlies", 9);
    let mut deaths = 0;
    while !command(&folder, "DEADLY", "1,2,3,7").status().unwrap().success() {
        deaths += 1;
        // Three in a row for each one, and before that one for each time that new ones died beside each other.
        assert!(deaths <= 16);
    }
    let entries = Home::open(&folder.join("library")).unwrap().entries().unwrap();
    let failed = entries.iter().enumerate().filter(|(_, entry)| entry.shown.grid.is_none());
    assert_eq!(failed.map(|(number, _)| number).collect::<Vec<_>>(), [1, 2, 3, 7]);
}

/// A long song that a power cut hits twice isn't condemned, also when it happens again after a good night.
#[test]
fn a_power_cut_doesnt_condemn_an_innocent_song() {
    let (folder, _) = filled("innocent", 3);
    kill_at(&folder, 1);
    kill_at(&folder, 1);
    let report = now(&folder);
    assert_eq!((report.failed.len(), report.stopped), (0, false));
    // It is finished, so its deaths are forgotten.
    let connection = rusqlite::Connection::open(folder.join("library/library.sqlite")).unwrap();
    let left = |table: &str| -> i64 {
        connection.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get(0)).unwrap()
    };
    assert_eq!((left("begun"), left("suspects")), (0, 0));
}

/// Deaths with another song between them aren't in a row.
#[test]
fn deaths_of_others_are_not_in_a_row() {
    let (folder, _) = filled("others", 3);
    let deaths = || -> Vec<i64> {
        let connection = rusqlite::Connection::open(folder.join("library/library.sqlite")).unwrap();
        let mut rows = connection
            .prepare("SELECT d.deaths FROM songs s LEFT JOIN suspects d ON d.id = s.id ORDER BY s.nr")
            .unwrap();
        rows.query_map([], |row| Ok(row.get::<_, Option<i64>>(0)?.unwrap_or(-1))).unwrap().map(Result::unwrap).collect()
    };
    kill_at(&folder, 0);
    kill_at(&folder, 0);
    // A run counts the deaths before it begins, so this one sees both and is stopped before it does anything.
    let look = || {
        let mut home = Home::open(&folder.join("library")).unwrap();
        home.prepare(&[&Fake::beats(1, 1.0)], 1, &AtomicBool::new(true), &mut |_, _, _| {}).unwrap();
        deaths()
    };
    let after = look();
    assert_eq!(after[0], 2);
    // A new song dies: the first one isn't in progress then.
    put(&folder, "music/99.wav", &wav(99)[..44 + 2 * (LENGTH as usize + 99)]);
    Home::open(&folder.join("library")).unwrap().look(&folder.join("music")).unwrap();
    kill_at(&folder, 99);
    let after = look();
    assert_eq!((after[0], after[3]), (0, 1), "{after:?}");
    kill_at(&folder, 0);
    assert_eq!(now(&folder).failed, []);
}

/// A stop that the program itself noticed is no death.
#[test]
fn a_stop_leaves_no_mark() {
    let (folder, _) = filled("no-mark", 6);
    for _ in 0..5 {
        let stop: &'static AtomicBool = Box::leak(Box::new(AtomicBool::new(false)));
        let slow = Fake::new("beats", 1, move |_| {
            stop.store(true, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(5));
            Err("stopped too late".into())
        });
        let mut home = Home::open(&folder.join("library")).unwrap();
        let all: [&dyn Analyser; 2] = [&slow, &Fake::key(1, 3)];
        assert!(home.prepare(&all, 2, stop, &mut |_, _, _| {}).unwrap().stopped);
        home.forget_failures().unwrap();
        let connection = rusqlite::Connection::open(folder.join("library/library.sqlite")).unwrap();
        let sql = "SELECT (SELECT count(*) FROM begun) + (SELECT count(*) FROM suspects)";
        assert_eq!(connection.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap(), 0);
    }
}
