//! Rules A8 to A10, I2 and M4, and the file with the waveforms.

use crate::common::{Fake, Short, engine_file, folder, prepare, put, wav};
use decks_analyse::Answer;
use decks_home::Home;
use decks_types::{AudioId, Damage};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

fn filled(name: &str, count: u32) -> (PathBuf, Home, Vec<AudioId>) {
    let folder = folder(name);
    for number in 0..count {
        put(&folder, &format!("music/{number:03}.wav"), &wav(number));
    }
    let mut home = Home::open(&folder.join("library")).unwrap();
    let ids = home.look(&folder.join("music")).unwrap().new;
    (folder, home, ids)
}

/// After this, a file that was just written counts as old enough to be trusted.
fn wait_until_old() {
    std::thread::sleep(Duration::from_millis(3100));
}

/// Makes the library believe that these files hold another song. Only reading them brings the truth back.
fn lie(folder: &Path) {
    let db = rusqlite::Connection::open(folder.join("library/library.sqlite")).unwrap();
    db.execute_batch("UPDATE files SET title = 'not read'; UPDATE songs SET title = 'not read'").unwrap();
}

/// Rule A10.
#[test]
fn only_new_and_changed_files_are_read_again() {
    let (folder, _, _) = filled("again", 6);
    let music = folder.join("music");
    let mut home = Home::open(&folder.join("library")).unwrap();
    // A file of a moment ago is read once more, and that is no news.
    assert_eq!([(); 2].map(|()| home.look(&music).unwrap().changed), [true, false]);
    put(&folder, "music/text.mp3", b"no music");
    wait_until_old();
    home.look(&music).unwrap();
    lie(&folder);
    let read = |home: &Home| -> Vec<usize> {
        let titles = home.entries().unwrap().into_iter().map(|entry| entry.song.title);
        titles.enumerate().filter(|(_, title)| title != "not read").map(|(number, _)| number).collect()
    };
    let scan = home.look(&music).unwrap();
    assert_eq!((read(&home), scan.unreadable.len(), scan.changed), (vec![], 1, false), "nothing changed");

    // Another size, the same size with another time, and the same size and time with other bytes.
    let old = std::fs::metadata(music.join("002.wav")).unwrap().modified().unwrap();
    let mut longer = wav(0);
    longer.extend(b"LIST\x04\0\0\0abcd");
    put(&folder, "music/000.wav", &longer);
    put(&folder, "music/001.wav", &wav(1));
    put(&folder, "music/002.wav", &wav(102));
    std::fs::File::options().append(true).open(music.join("002.wav")).unwrap().set_modified(old).unwrap();
    // Another file in the place of the old one, with everything the same that a program can set.
    let copy = put(&folder, "003.wav", &wav(103));
    let old = std::fs::metadata(music.join("003.wav")).unwrap().modified().unwrap();
    std::fs::File::options().append(true).open(&copy).unwrap().set_modified(old).unwrap();
    std::fs::rename(copy, music.join("003.wav")).unwrap();
    let scan = home.look(&music).unwrap();
    assert_eq!((scan.new.len(), scan.gone.len()), (2, 2), "the two with other music are other songs");
    assert!(scan.changed);
    assert_eq!(read(&home), [0, 1, 6, 7]);

    let mut told = Vec::new();
    home.scan(&music, true, &AtomicBool::new(false), &mut |done, all| told.push((done, all))).unwrap();
    assert_eq!(read(&home), [0, 1, 4, 5, 6, 7], "the owner asked for all");
    assert_eq!((told.first(), told.last()), (Some(&(0, 7)), Some(&(7, 7))));
}

/// A file can change twice in the same moment of the clock. So one that is very new is read again.
#[test]
fn a_file_that_was_just_written_isnt_trusted() {
    let (folder, mut home, _) = filled("young", 2);
    lie(&folder);
    home.look(&folder.join("music")).unwrap();
    assert!(home.entries().unwrap().iter().all(|entry| entry.song.title != "not read"));
}

#[test]
fn a_look_that_is_stopped_keeps_what_it_read() {
    let folder = folder("half");
    for number in 0..10 {
        put(&folder, &format!("music/{number}.wav"), &wav(number));
    }
    let mut home = Home::open(&folder.join("library")).unwrap();
    let stop = AtomicBool::new(false);
    let scan = home.scan(&folder.join("music"), false, &stop, &mut |done, _| stop.store(done == 3, Ordering::Relaxed));
    let scan = scan.unwrap();
    assert!(scan.stopped);
    assert_eq!((scan.new.len(), scan.gone.len()), (4, 0));
    // The files that it didn't come to aren't gone.
    home.look(&folder.join("music")).unwrap();
    assert_eq!(home.library().songs.len(), 10);
    stop.store(false, Ordering::Relaxed);
    let scan = home.scan(&folder.join("music"), true, &stop, &mut |done, _| stop.store(done == 3, Ordering::Relaxed));
    assert_eq!(scan.unwrap().gone, []);
    assert_eq!(home.library().songs.len(), 10);
}

/// Rule I2: when the first file goes, the tags of the next one count.
#[test]
fn the_tags_of_the_first_file_count() {
    let (folder, mut home, ids) = filled("tags", 1);
    put(&folder, "music/a second one.wav", &wav(0));
    let title = |home: &Home| home.entries().unwrap()[0].song.title.clone();
    home.look(&folder.join("music")).unwrap();
    assert_eq!(title(&home), "000");
    assert_eq!(home.entries().unwrap()[0].files.len(), 2);
    std::fs::remove_file(folder.join("music/000.wav")).unwrap();
    let scan = home.look(&folder.join("music")).unwrap();
    assert_eq!((title(&home).as_str(), scan.gone, scan.moved), ("a second one", vec![], vec![]));
    std::fs::remove_file(folder.join("music/a second one.wav")).unwrap();
    assert_eq!(home.look(&folder.join("music")).unwrap().gone, ids);
    let entry = &home.entries().unwrap()[0];
    assert_eq!((entry.song.title.as_str(), entry.files.len()), ("a second one", 0), "a gone song keeps its name");
}

#[test]
fn a_folder_that_is_forgotten_loses_nothing() {
    let (folder, mut home, ids) = filled("forget", 3);
    put(&folder, "music/in/a.wav", &wav(50));
    put(&folder, "music/in/list.m3u", b"a.wav\n");
    let music = folder.join("music");
    home.look(&music).unwrap();
    home.look(&music.join("in")).unwrap();
    assert_eq!(home.folders().unwrap(), [music.clone(), music.join("in")]);
    prepare(&mut home, &[&Fake::beats(1, 120.0)]);
    home.forget_folder(&music).unwrap();
    assert_eq!(home.folders().unwrap(), [music.join("in")]);
    assert_eq!(home.library().songs.len(), 1, "the inner folder was added too");
    home.forget_folder(&music.join("in")).unwrap();
    assert!(home.forget_folder(&music.join("in")).is_err());
    assert_eq!((home.library().songs.len(), home.playlists().unwrap().len(), home.entries().unwrap().len()), (0, 0, 4));
    let scan = home.look(&music).unwrap();
    assert_eq!((scan.new, scan.moved, scan.gone), (vec![], vec![], vec![]));
    let beats = Fake::beats(1, 120.0);
    prepare(&mut home, &[&beats]);
    assert_eq!((beats.asked(), home.playlists().unwrap().len()), (0, 2));
    assert_eq!(home.library().songs.iter().filter(|song| song.found_grid.is_some()).count(), ids.len() + 1);
}

/// Rule A8.
#[test]
fn damage_is_kept_and_shown() {
    let (folder, mut home, ids) = filled("damage", 1);
    let mut mp3 = std::fs::read(engine_file("mp3_xing.mp3")).unwrap();
    let middle = mp3.len() / 2;
    // The start of a frame stays, and what is in it is nonsense.
    mp3.truncate(middle);
    put(&folder, "music/cut.mp3", &mp3);
    let new = home.look(&folder.join("music")).unwrap().new[0];
    let mut told = Vec::new();
    let beats = Fake::beats(1, 120.0);
    let report = home.prepare(&[&beats], 1, &AtomicBool::new(false), &mut |done, all, name| {
        told.push(format!("{done} of {all} {name}"));
    });
    let report = report.unwrap();
    assert_eq!(told, ["0 of 2 ", "1 of 2 000", "2 of 2 cut"]);
    let [(id, damage)] = report.damaged[..] else { panic!("{:?}", report.damaged) };
    assert!(id == new && damage.cut, "{damage:?}");
    let of = |home: &Home, id| home.library().songs.iter().find(|song| song.id == id).unwrap().damage;
    assert_eq!((of(&home, new), of(&home, ids[0])), (damage, Damage::default()));
    // The next run has nothing to unpack, but nobody forgets.
    assert_eq!(prepare(&mut home, &[&Fake::beats(1, 120.0)]).damaged, []);
    let home = Home::open(&folder.join("library")).unwrap();
    assert_eq!(of(&home, new), damage);
}

/// Rule A9: a run without the model neither replaces the answers with it, nor asks for them again.
#[test]
fn answers_with_the_model_stay() {
    let (folder, mut home, _) = filled("model", 3);
    let (without, with) = (Fake::beats(1, 100.0), Fake::beats(1001, 200.0));
    let tempo = |home: &Home| home.library().songs.iter().map(|song| song.found_grid.unwrap().bpm).collect::<Vec<_>>();
    prepare(&mut home, &[&without]);
    assert_eq!(prepare(&mut home, &[&with]).done.len(), 3);
    assert_eq!(prepare(&mut home, &[&without]).kept, 3);
    assert_eq!(tempo(&home), [200.0; 3]);
    drop(home);
    // Another decoder comes, and the model is away. The old answers don't count now, but they aren't deleted.
    let mut home = Home::open_with_decoder(&folder.join("library"), 7).unwrap();
    assert_eq!(prepare(&mut home, &[&without]).done.len(), 3);
    assert_eq!(tempo(&home), [100.0; 3]);
    assert_eq!(tempo(&Home::open(&folder.join("library")).unwrap()), [200.0; 3]);
    assert_eq!(prepare(&mut home, &[&with]).done.len(), 3);
    assert_eq!(tempo(&home), [200.0; 3]);
}

/// The waveforms can be made again, so a file that is gone or damaged costs nothing else.
#[test]
fn waveforms_are_made_again() {
    let (folder, mut home, ids) = filled("waves", 40);
    let (beats, wave) = (Fake::beats(1, 120.0), Fake::wave(1));
    prepare(&mut home, &[&beats, &wave]);
    let good: Vec<_> = ids.iter().map(|id| home.wave(*id).unwrap().unwrap()).collect();
    drop(home);
    let file = folder.join("library/waves.sqlite");
    let whole = std::fs::read(&file).unwrap();
    let missing = |home: &Home| {
        let entries = home.entries().unwrap();
        entries.iter().filter(|entry| entry.missing.iter().any(|(name, _)| name == "wave")).count()
    };
    for kind in ["gone", "empty", "text", "start", "middle", "one byte"] {
        let mut bytes = whole.clone();
        match kind {
            "gone" => std::fs::remove_file(&file).unwrap(),
            "empty" => bytes.clear(),
            "text" => bytes = b"something else ".repeat(900),
            "start" => bytes[..200].fill(0xaa),
            "middle" => bytes[4096..].fill(0xaa),
            _ => {
                // SQLite can leave an old copy of a row in the file. Only one of them is read.
                let places = whole.windows(good[7].len()).enumerate().filter(|(_, some)| *some == good[7]);
                places.for_each(|(at, _)| bytes[at + 30] ^= 1);
            }
        }
        if kind != "gone" {
            std::fs::write(&file, bytes).unwrap();
        }
        let mut home = Home::open(&folder.join("library")).unwrap();
        // Never a wrong one.
        for (id, good) in ids.iter().zip(&good) {
            assert!(home.wave(*id).unwrap().is_none_or(|wave| wave == *good), "{kind}");
        }
        assert!(missing(&home) > 0, "{kind}: the owner sees that some are missing");
        beats.asked();
        let report = prepare(&mut home, &[&beats, &wave]);
        assert_eq!((beats.asked(), report.failed.len()), (0, 0), "{kind}: nothing else is lost");
        assert_eq!(missing(&home), 0, "{kind}");
        for (id, good) in ids.iter().zip(&good) {
            assert_eq!(home.wave(*id).unwrap().as_ref(), Some(good), "{kind}");
        }
    }
}

/// Rules I2 and A7, for one song that a copy holds.
#[test]
fn still_looks_at_the_file() {
    let (folder, home, ids) = filled("still", 2);
    let file = folder.join("music/000.wav");
    assert!(home.still(ids[0], &file) && !home.still(ids[1], &file));
    // A file that nobody has looked at yet.
    let copy = put(&folder, "copy.wav", &wav(0));
    assert!(home.still(ids[0], &copy) && !home.still(ids[1], &copy));
    put(&folder, "music/000.wav", &wav(1));
    assert!(!home.still(ids[0], &file) && home.still(ids[1], &file));
    std::fs::remove_file(&file).unwrap();
    assert!(!home.still(ids[0], &file));
}

/// Rule M4.
#[test]
fn only_one_analyses_or_writes_a_stick() {
    let (folder, mut home, ids) = filled("busy", 2);
    let mut other = Home::open(&folder.join("library")).unwrap();
    let busy = home.busy().unwrap();
    let why = other.busy().unwrap_err().0;
    assert!(why.contains("Another program"), "{why}");
    let go = AtomicBool::new(false);
    assert!(other.prepare(&[&Fake::beats(1, 1.0)], 1, &go, &mut |_, _, _| {}).is_err());
    assert!(Home::restore(&folder.join("library"), Path::new("x")).is_err());
    // Everything else works at the same time.
    other.correct(ids[0], decks_types::What::Key(None)).unwrap();
    other.look(&folder.join("music")).unwrap();
    // The one who has it can analyse without giving it back.
    assert_eq!(prepare(&mut home, &[&Fake::beats(1, 100.0)]).done.len(), 2);
    assert!(other.busy().is_err());
    drop(busy);
    drop(other.busy().unwrap());
    // Also in the middle of a run.
    let library = folder.join("library");
    let asks = Fake::new("beats", 2, move |_| {
        assert!(Home::open(&library).unwrap().busy().is_err());
        Ok(Answer::Grid { grid: None, beats_doubt: false, bar_doubt: false })
    });
    assert_eq!(prepare(&mut home, &[&asks]).done.len(), 2);
}

/// The number of the library on each stick never goes down.
#[test]
fn numbers_of_sticks() {
    let (folder, mut home, _) = filled("sticks", 1);
    assert_eq!(home.stick_number(5).unwrap(), None);
    for (number, want) in [(3, 3), (2, 3), (9, 9)] {
        home.wrote(5, number).unwrap();
        assert_eq!(home.stick_number(5).unwrap(), Some(want));
    }
    home.wrote(u64::MAX, u64::MAX).unwrap();
    let home = Home::open(&folder.join("library")).unwrap();
    assert_eq!((home.stick_number(5).unwrap(), home.stick_number(u64::MAX).unwrap()), (Some(9), Some(u64::MAX)));
}

/// Rule A7: a folder that isn't there now says nothing about its songs.
#[test]
fn songs_of_a_disk_that_isnt_connected_stay() {
    let folder = folder("unplugged");
    let (disk, other) = (folder.join("disk"), folder.join("other"));
    put(&disk, "a.wav", &wav(1));
    put(&disk, "b.wav", &wav(2));
    put(&other, "c.wav", &wav(3));
    let mut home = Home::open(&folder.join("library")).unwrap();
    let ids = home.look(&disk).unwrap().new;
    home.look(&other).unwrap();
    assert!(!home.is_away(&disk).unwrap());

    std::fs::rename(&disk, folder.join("unplugged")).unwrap();
    // On some computers, an empty folder is left where the disk was.
    for empty in [false, true] {
        if empty {
            std::fs::create_dir(&disk).unwrap();
        }
        assert_eq!(home.look(&other).unwrap().gone, [], "{empty}");
        assert!(home.is_away(&disk).unwrap() && !home.is_away(&other).unwrap());
        assert!(!home.is_away(&folder).unwrap(), "the folder around both is there");
        let pack = home.pack(None).unwrap();
        assert_eq!((pack.files.len(), &pack.left_out, &pack.away), (1, &ids, &ids), "{empty}");
    }
    std::fs::remove_dir(&disk).unwrap();
    std::fs::rename(folder.join("unplugged"), &disk).unwrap();
    assert_eq!(home.pack(None).unwrap().files.len(), 3);
    // A Mac can say that a program may not look into a folder.
    let may = |mode| std::fs::set_permissions(&disk, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
    may(0);
    let (gone, is_away) = (home.look(&other).unwrap().gone, home.is_away(&disk).unwrap());
    may(0o755);
    assert_eq!((gone, is_away), (vec![], true));

    // One file is gone, and its folder is there: then it is really gone.
    std::fs::remove_file(disk.join("b.wav")).unwrap();
    let pack = home.pack(None).unwrap();
    assert_eq!((&pack.left_out[..], &pack.away[..]), (&ids[1..], &[][..]));
    assert_eq!(home.look(&other).unwrap().gone, ids[1..]);

    // The folder has another name now: its song is there, so it has moved.
    std::fs::rename(&disk, folder.join("new name")).unwrap();
    let scan = home.look(&folder.join("new name")).unwrap();
    assert_eq!((&scan.moved[..], &scan.gone[..]), (&ids[..1], &ids[1..]));
    let entries = home.entries().unwrap();
    assert_eq!(entries.iter().find(|one| one.song.id == ids[0]).unwrap().files, [folder.join("new name/a.wav")]);
    // A folder that is gone can still be forgotten, however it is typed.
    assert!(!home.is_away(&disk).unwrap());
    home.forget_folder(Path::new(&format!("{}/", disk.display()))).unwrap();
    assert_eq!(home.folders().unwrap(), [other, folder.join("new name")]);
}

/// Nothing that looks like music is left out in silence.
#[test]
fn what_isnt_taken_is_told() {
    let folder = folder("odd names");
    let music = folder.join("music");
    for (number, name) in ["...Baby.wav", "...And Justice/One.wav", "plain.wav"].into_iter().enumerate() {
        put(&music, name, &wav(number as u32));
    }
    for name in [".hidden.wav", ".gone.mp3.icloud", "a.ogg", "b.OPUS", "._plain.wav", ".Trashes/x.wav", "notes.txt"] {
        put(&music, name, &wav(9));
    }
    put(&music, "DECKS/MUSIC/copy.wav", &wav(10));
    put(&music, "DECKS/LIBRARY.1", b"ours");
    put(&music, "My/DECKS/mine.wav", &wav(11));
    put(&folder, "disk/linked.wav", &wav(12));
    for (to, name) in [("../disk", "Disk"), ("nowhere", "broken.mp3"), ("plain.wav", "same.wav")] {
        std::os::unix::fs::symlink(to, music.join(name)).unwrap();
    }
    let mut home = Home::open(&folder.join("library")).unwrap();
    let scan = home.look(&music).unwrap();
    assert_eq!(scan.new.len(), 4, "{scan:?}");
    let told: Vec<_> = scan.unreadable.iter().map(|(file, _)| file.strip_prefix(&music).unwrap()).collect();
    let wanted = [".hidden.wav", "Disk", "a.ogg", "b.OPUS", "broken.mp3", "gone.mp3"];
    assert_eq!(told, wanted.map(Path::new), "{scan:?}");
}
