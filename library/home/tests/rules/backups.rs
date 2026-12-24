//! Rules M2 and M3: a backup each day, and going back to one.

use crate::common::{Fake, Short, folder, prepare, put, wav};
use decks_home::Home;
use decks_types::{AudioId, Correction, Device, Field, Grid, Stamp, What};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

fn filled(name: &str, count: u32) -> (PathBuf, Home, Vec<AudioId>) {
    let folder = folder(name);
    for number in 0..count {
        put(&folder, &format!("music/{number}.wav"), &wav(number));
    }
    let mut home = Home::open(&folder.join("library")).unwrap();
    let ids = home.look(&folder.join("music")).unwrap().new;
    (folder, home, ids)
}

fn grid(bpm: f64) -> What {
    What::Grid(Some(Grid { bpm, first: 0.05, bar: true }))
}

fn name(file: &Path) -> String {
    file.file_name().unwrap().to_str().unwrap().into()
}

/// What is in the backup, when it is taken alone.
fn inside(folder: &Path, backup: &Path) -> Home {
    let alone = folder.join("alone");
    let _ = std::fs::remove_dir_all(&alone);
    Home::restore(&alone, backup).unwrap().home
}

/// Gives the backup of today the name of an earlier day.
fn age(backup: &Path, days: u64) {
    let sqlite = rusqlite::Connection::open_in_memory().unwrap();
    let day: String = sqlite.query_row("SELECT date('now', ?)", [format!("-{days} days")], |row| row.get(0)).unwrap();
    std::fs::rename(backup, backup.with_file_name(format!("library {day}.sqlite"))).unwrap();
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs()
}

#[test]
fn a_backup_comes_before_the_first_change_of_the_day() {
    let (folder, mut home, ids) = filled("daily", 3);
    let library = folder.join("library");
    assert_eq!(Home::backups(&library).unwrap(), Vec::<PathBuf>::new(), "an empty library needs none");
    let first = home.correct(ids[0], grid(120.0)).unwrap();
    let [backup] = &Home::backups(&library).unwrap()[..] else { panic!() };
    let today = seconds(SystemTime::now()) / 86_400;
    let modified = seconds(std::fs::metadata(backup).unwrap().modified().unwrap()) / 86_400;
    assert!(name(backup).starts_with("library 20") && name(backup).ends_with(".sqlite") && modified == today);
    let old = inside(&folder, backup);
    assert_eq!((old.entries().unwrap().len(), old.history(ids[0], Field::Grid).unwrap()), (3, vec![]));
    // The same day, and the same again with another program.
    home.correct(ids[1], grid(121.0)).unwrap();
    assert_eq!(home.backup_if_due().unwrap(), None);
    assert_eq!(Home::open(&library).unwrap().backup_if_due().unwrap(), None);
    // The next day.
    age(backup, 1);
    let mut home = Home::open(&library).unwrap();
    home.correct(ids[2], grid(122.0)).unwrap();
    let all = Home::backups(&library).unwrap();
    assert_eq!(all.len(), 2);
    assert!(name(&all[0]) > name(&all[1]), "the newest first: {all:?}");
    let new = inside(&folder, &all[0]);
    assert_eq!(new.history(ids[0], Field::Grid).unwrap(), [first]);
    assert_eq!(new.history(ids[2], Field::Grid).unwrap(), []);
}

#[test]
fn old_backups_go_and_other_files_stay() {
    let (folder, mut home, _) = filled("old", 1);
    let library = folder.join("library");
    for days in (1..=100).rev() {
        let backup = home.backup_if_due().unwrap().unwrap();
        age(&backup, days);
        home = Home::open(&library).unwrap();
    }
    put(&library, "backups/library of Zor.sqlite", b"mine");
    home.backup_if_due().unwrap().unwrap();
    assert_eq!(Home::backups(&library).unwrap().len(), 15);
    assert!(library.join("backups/library of Zor.sqlite").exists());
    assert!(inside(&folder, &Home::backups(&library).unwrap()[14]).entries().is_ok());
}

/// Damages the pages of a table in the file, without the first page.
fn damage(library: &Path, table: &str) {
    let file = library.join("library.sqlite");
    let pages: Vec<u32> = {
        let db = rusqlite::Connection::open(&file).unwrap();
        let sql = "SELECT rootpage FROM sqlite_schema WHERE tbl_name = ? AND rootpage > 0";
        let mut rows = db.prepare(sql).unwrap();
        rows.query_map([table], |row| row.get(0)).unwrap().map(Result::unwrap).collect()
    };
    let mut bytes = std::fs::read(&file).unwrap();
    for page in pages {
        let page = page as usize;
        bytes[(page - 1) * 4096..page * 4096].fill(0xa5);
    }
    std::fs::write(file, bytes).unwrap();
}

#[test]
fn a_damaged_library_is_never_backed_up() {
    let (folder, mut home, ids) = filled("damaged", 30);
    let library = folder.join("library");
    let said = home.correct(ids[0], grid(123.456)).unwrap();
    for days in (1..=9).rev() {
        let backup = Home::backups(&library).unwrap()[0].clone();
        std::fs::copy(&backup, library.join("kept")).unwrap();
        age(&backup, days);
        std::fs::rename(library.join("kept"), backup).unwrap();
    }
    std::fs::remove_file(&Home::backups(&library).unwrap()[0]).unwrap();
    let before = Home::backups(&library).unwrap();
    assert_eq!(before.len(), 9);
    drop(home);
    let good = std::fs::read(library.join("library.sqlite")).unwrap();

    // One bit in the number that the owner said. SQLite can't see that, but the checksum of the correction can.
    let mut one_bit = good.clone();
    let place = one_bit.windows(8).position(|some| some == 123.456_f64.to_be_bytes()).unwrap();
    one_bit[place + 6] ^= 1;
    std::fs::write(library.join("library.sqlite"), one_bit).unwrap();
    let check = |kind: &str| {
        let mut home = Home::open(&library).unwrap();
        let why = home.backup_if_due().unwrap_err().0;
        assert!(why.contains("damaged"), "{kind}: {why}");
        assert!(home.correct(ids[1], grid(1.0)).is_err(), "{kind}: nothing is written into a damaged file");
        assert!(home.look(&folder.join("music")).is_err(), "{kind}");
        assert_eq!(Home::backups(&library).unwrap(), before, "{kind}: no backup was made, and none was deleted");
        let files = std::fs::read_dir(library.join("backups")).unwrap().count();
        assert_eq!(files, before.len(), "{kind}: nothing half finished stays");
    };
    check("one bit");
    for table in ["files", "songs", "answers", "corrections"] {
        std::fs::write(library.join("library.sqlite"), &good).unwrap();
        damage(&library, table);
        check(table);
    }
    std::fs::write(library.join("library.sqlite"), &good).unwrap();
    let mut home = Home::open(&library).unwrap();
    home.backup_if_due().unwrap().unwrap();
    assert_eq!(home.history(ids[0], Field::Grid).unwrap(), [said]);
}

fn said_after(home: &mut Home, ids: &[AudioId]) -> Vec<Correction> {
    let player = Stamp { count: 50, by: Device(9) };
    let one = Correction { id: ids[1], what: grid(99.0), stamp: player, replaces: vec![], decoder: 1 };
    let mut said = home.take(&[one]).unwrap();
    said.push(home.correct(ids[2], grid(130.0)).unwrap());
    said.push(home.correct(ids[2], What::Found(Field::Grid)).unwrap());
    said
}

/// Rule M3, for a present file that is fine, damaged in different places, or gone, also with the small file beside it.
#[test]
fn going_back_keeps_what_the_owner_said_since() {
    for kind in ["fine", "songs", "files", "start", "text", "gone", "both"] {
        let (folder, mut home, ids) = filled(&format!("back-{kind}"), 5);
        let library = folder.join("library");
        let before = home.correct(ids[0], grid(120.0)).unwrap();
        // The backup of the first change of the day is too early for this test. Another day comes.
        age(&Home::backups(&library).unwrap()[0], 1);
        let mut home = Home::open(&library).unwrap();
        prepare(&mut home, &[&Fake::beats(1, 77.0), &Fake::wave(1)]);
        let since = said_after(&mut home, &ids);
        home.wrote(3, 12).unwrap();
        let device = home.device();
        let backup = Home::backups(&library).unwrap()[0].clone();
        drop(home);
        let file = library.join("library.sqlite");
        match kind {
            "songs" | "files" => damage(&library, kind),
            "start" => {
                let mut bytes = std::fs::read(&file).unwrap();
                bytes[..1000].fill(0);
                std::fs::write(&file, bytes).unwrap();
            }
            "text" => std::fs::write(&file, "nothing is left ".repeat(2000)).unwrap(),
            "gone" => std::fs::remove_file(&file).unwrap(),
            "both" => {
                std::fs::remove_file(&file).unwrap();
                std::fs::remove_file(library.join("library.last")).unwrap();
            }
            _ => {}
        }
        let present = std::fs::read(&file).ok();

        let mut home = Home::restore(&library, &backup).unwrap().home;
        assert_ne!(home.device(), device, "{kind}: rule C5");
        assert_eq!(home.entries().unwrap().len(), 5, "{kind}");
        assert_eq!(home.history(ids[0], Field::Grid).unwrap(), [before], "{kind}");
        let lost = matches!(kind, "text" | "gone" | "both");
        let got = [home.history(ids[1], Field::Grid).unwrap(), home.history(ids[2], Field::Grid).unwrap()].concat();
        assert_eq!(got, if lost { vec![] } else { since.clone() }, "{kind}");
        assert_eq!(home.stick_number(3).unwrap(), (!lost).then_some(12), "{kind}");
        let next = home.correct(ids[3], grid(140.0)).unwrap();
        assert_eq!(next.stamp.by, home.device());
        // The small file still knows how far this Mac has counted, also when nothing of the library is left.
        assert_eq!(next.stamp.count, if kind == "both" { 2 } else { 53 }, "{kind}");
        // The answers since then are made again.
        prepare(&mut home, &[&Fake::beats(1, 77.0), &Fake::wave(1)]);
        assert!(home.entries().unwrap().iter().all(|entry| entry.missing.len() == 1 && !entry.files.is_empty()));

        // The present file is still there, as it was.
        let aside: Vec<_> = std::fs::read_dir(&library).unwrap().map(|entry| entry.unwrap().path()).collect();
        let aside: Vec<_> = aside.iter().filter(|file| name(file).starts_with("library before 20")).collect();
        assert_eq!(aside.len(), usize::from(!matches!(kind, "gone" | "both")), "{kind}");
        assert_eq!(aside.first().map(|file| std::fs::read(file).unwrap()), present, "{kind}");
        assert!(!library.join("restoring").exists() && !library.join("damaged").exists());
        // Going back twice on the same day.
        drop(home);
        let home = Home::restore(&library, &backup).unwrap().home;
        assert_eq!(home.history(ids[3], Field::Grid).unwrap(), [next], "{kind}");
    }
}

/// Corrections in a damaged table: those on the other pages are still read.
#[test]
fn corrections_are_saved_from_a_damaged_table() {
    let (folder, mut home, ids) = filled("salvage", 1);
    let library = folder.join("library");
    home.backup_if_due().unwrap().unwrap();
    let backup = Home::backups(&library).unwrap()[0].clone();
    let stamp = |count| Stamp { count, by: Device(9) };
    let one = |count| Correction { id: ids[0], what: grid(99.0), stamp: stamp(count), replaces: vec![], decoder: 1 };
    let all: Vec<_> = (1..=2000).map(one).collect();
    home.take(&all).unwrap();
    drop(home);
    let file = library.join("library.sqlite");
    let mut bytes = std::fs::read(&file).unwrap();
    // A page with corrections in the middle of the table: it holds the 1,000th.
    let db = rusqlite::Connection::open(&file).unwrap();
    let sum: i64 = db.query_row("SELECT sum FROM corrections WHERE nr = 1000", [], |row| row.get(0)).unwrap();
    drop(db);
    let place = bytes.windows(8).position(|some| some == sum.to_be_bytes()).unwrap();
    bytes[place / 4096 * 4096..][..4096].fill(0);
    std::fs::write(&file, bytes).unwrap();

    let restored = Home::restore(&library, &backup).unwrap();
    let got = restored.home.history(ids[0], Field::Grid).unwrap();
    assert!((1900..2000).contains(&got.len()), "{}", got.len());
    assert_eq!(restored.lost, Some(2000 - got.len()));
    assert!(got.iter().all(|one| all.contains(one) && one.stamp.count != 1000));
}

/// A backup that is damaged itself changes nothing.
#[test]
fn a_damaged_backup_isnt_used() {
    let (folder, mut home, ids) = filled("bad-backup", 20);
    let library = folder.join("library");
    let said = home.correct(ids[0], grid(120.0)).unwrap();
    let backup = Home::backups(&library).unwrap()[0].clone();
    let good = std::fs::read(&backup).unwrap();
    for (at, long) in [(0, 100), (4096, 4096), (5 * 4096, 4 * 4096), (good.len() / 2, good.len() / 2)] {
        let mut bytes = good.clone();
        bytes[at..][..long].fill(0x5a);
        std::fs::write(&backup, bytes).unwrap();
        assert!(Home::restore(&library, &backup).is_err(), "from byte {at}");
    }
    std::fs::write(&backup, &good[..good.len() - 4096]).unwrap();
    assert!(Home::restore(&library, &backup).is_err(), "cut");
    assert!(Home::restore(&library, &library.join("backups/none.sqlite")).is_err());
    assert!(!library.join("backups/none.sqlite").exists());
    // It is still the same library, for the one who has it open too.
    let next = home.correct(ids[0], grid(121.0)).unwrap();
    assert_eq!(home.history(ids[0], Field::Grid).unwrap(), [said, next]);
}

/// Another window that is still open must not write into the old file.
#[test]
fn an_open_library_notices_that_it_was_exchanged() {
    let (folder, mut home, ids) = filled("exchanged", 2);
    let library = folder.join("library");
    home.correct(ids[0], grid(120.0)).unwrap();
    let backup = Home::backups(&library).unwrap()[0].clone();
    let new = Home::restore(&library, &backup).unwrap().home;
    let why = home.correct(ids[1], grid(121.0)).unwrap_err().0;
    assert!(why.contains("Start the program again"), "{why}");
    assert_eq!(new.history(ids[0], Field::Grid).unwrap().len(), 1);
}

/// The program that makes a backup, or goes back to one, until it is killed.
#[test]
#[ignore = "only started by the other test"]
fn the_program_that_is_killed() {
    let Some(library) = std::env::var_os("BACKUP_FOLDER") else { return };
    let library = Path::new(&library);
    let old = Home::backups(library).unwrap()[0].clone();
    loop {
        let mut home = Home::open(library).unwrap();
        if let Some(new) = home.backup_if_due().unwrap() {
            std::fs::remove_file(new).unwrap();
        }
        drop(home);
        Home::restore(library, &old).unwrap();
    }
}

/// `KILLS=10` does ten times as much, for GitHub.
#[test]
fn a_program_that_is_killed_leaves_no_bad_backup() {
    let times = std::env::var("KILLS").map_or(1, |times| times.parse::<u64>().unwrap());
    let (folder, mut home, ids) = filled("killed-backup", 2);
    let library = folder.join("library");
    // Enough to copy that a kill can fall into the middle.
    let stamp = |count| Stamp { count, by: Device(9) };
    let one = |count| Correction { id: ids[0], what: grid(99.0), stamp: stamp(count), replaces: vec![], decoder: 1 };
    home.take(&(1..=5000).map(one).collect::<Vec<_>>()).unwrap();
    std::fs::remove_file(&Home::backups(&library).unwrap()[0]).unwrap();
    drop(home);
    let mut home = Home::open(&library).unwrap();
    age(&home.backup_if_due().unwrap().unwrap(), 1);
    drop(home);
    // Each time that somebody went back leaves the older file. Deletes them, and says how many there were.
    let clear = || {
        let files = std::fs::read_dir(&library).unwrap().map(|entry| entry.unwrap().path());
        let old = files.filter(|file| name(file).starts_with("library before"));
        old.map(|file| std::fs::remove_file(file).unwrap()).count()
    };
    // The kills have to fall into all of the work, also on a slow disk. Making a backup takes about as long as going back.
    let start = Instant::now();
    drop(Home::restore(&library, &Home::backups(&library).unwrap()[0]).unwrap());
    let long = (3 * start.elapsed().as_micros() as u64).max(150_000);
    assert_eq!(clear(), 1);
    let (mut unfinished, mut aside) = (0, 0);
    for round in 0..15 * times {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "backups::the_program_that_is_killed", "--ignored"])
            .env("BACKUP_FOLDER", &library)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_micros(3_000 + (round * 7_919) % 10_007 * long / 10_007));
        assert!(child.try_wait().unwrap().is_none(), "it broke off by itself");
        child.kill().unwrap();
        child.wait().unwrap();
        let entries = std::fs::read_dir(library.join("backups")).unwrap();
        unfinished += usize::from(entries.count() > Home::backups(&library).unwrap().len());
        for backup in Home::backups(&library).unwrap() {
            assert_eq!(inside(&folder, &backup).history(ids[0], Field::Grid).unwrap().len(), 5000, "round {round}");
        }
        assert!(library.join("library.sqlite").exists());
        let home = Home::open(&library).unwrap();
        assert_eq!(home.history(ids[0], Field::Grid).unwrap().len(), 5000, "round {round}");
        aside += clear();
    }
    println!("{unfinished} kills left something half finished, {aside} went back to a backup before, in {long} µs");
    assert!(unfinished > 0 && aside > 0);
}

/// An empty file in the place of the library would hide that all corrections are gone.
#[test]
fn an_empty_library_beside_backups_is_an_error() {
    let (folder, mut home, ids) = filled("emptied", 2);
    let library = folder.join("library");
    home.correct(ids[0], grid(120.0)).unwrap();
    drop(home);
    for gone in [false, true] {
        match gone {
            true => std::fs::remove_file(library.join("library.sqlite")).unwrap(),
            false => std::fs::write(library.join("library.sqlite"), b"").unwrap(),
        }
        let why = Home::open(&library).unwrap_err().0;
        assert!(why.contains("there are backups"), "{why}");
    }
    let backup = Home::backups(&library).unwrap()[0].clone();
    let restored = Home::restore(&library, &backup).unwrap();
    assert_eq!((restored.lost, restored.home.entries().unwrap().len()), (None, 2));
}

/// Rule M3: whoever goes back hears how much is lost, and keeps the folders that were added since then.
#[test]
fn going_back_says_what_is_lost() {
    let (folder, mut home, ids) = filled("count lost", 3);
    let library = folder.join("library");
    home.correct(ids[0], grid(120.5)).unwrap();
    home.backup_if_due().unwrap();
    let backup = Home::backups(&library).unwrap()[0].clone();
    // The first one is in this backup too.
    std::fs::remove_file(&backup).unwrap();
    drop(home);
    let mut home = Home::open(&library).unwrap();
    home.backup_if_due().unwrap().unwrap();
    for (id, bpm) in ids.iter().zip([121.5, 122.5, 123.5]) {
        home.correct(*id, grid(bpm)).unwrap();
    }
    put(&folder, "later/x.wav", &wav(50));
    home.look(&folder.join("later")).unwrap();
    drop(home);
    let file = library.join("library.sqlite");
    let good = std::fs::read(&file).unwrap();
    for (damaged, lost) in [(&[][..], 0), (&[120.5][..], 0), (&[122.5][..], 1), (&[120.5, 121.5, 123.5][..], 2)] {
        let mut bytes = good.clone();
        for bpm in damaged {
            let at = bytes.windows(8).position(|eight| eight == f64::to_be_bytes(*bpm)).unwrap();
            bytes[at + 7] ^= 1;
        }
        std::fs::write(&file, bytes).unwrap();
        let restored = Home::restore(&library, &backup).unwrap();
        assert_eq!(restored.lost, Some(lost), "{damaged:?}");
        assert_eq!(restored.home.folders().unwrap(), [folder.join("music"), folder.join("later")]);
    }
}
