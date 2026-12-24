//! Rules 13 to 25a, with small made-up files and made-up analysers.

mod common;

use common::{Fake, MAC, engine_file, folder, prepare, put, wav};
use library_prepare::{Analyser, Answer, Master};
use library_types::{AudioId, Correction, Device, Field, Grid, Key, Library, Song, What};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// An odd number of bits, to see that each one of them comes back.
const BY_HAND: Grid = Grid { bpm: 123.456_789_012_345_67, first: 0.1 + 0.2, bar: true };

fn song(library: &Library, id: AudioId) -> &Song {
    library.songs.iter().find(|song| song.id == id).unwrap()
}

/// `count` files in a folder, and a library that knows them. The ids are in the order of the files.
fn filled(name: &str, count: u32) -> (std::path::PathBuf, Master, Vec<AudioId>) {
    let folder = folder(name);
    for number in 0..count {
        put(&folder, &format!("music/{number:03}.wav"), &wav(number));
    }
    let mut master = Master::open(&folder.join("library.db"), MAC).unwrap();
    let ids = master.scan(&folder.join("music")).unwrap().new;
    assert_eq!(ids.len(), count as usize);
    (folder, master, ids)
}

#[test]
fn a_better_analyser_changes_everything_except_what_the_owner_said() {
    let (folder, mut master, ids) = filled("better", 6);
    let (beats, key, wave) = (Fake::beats(1, 120.0), Fake::key(1, 3), Fake::wave(1));
    let all: [&dyn Analyser; 3] = [&beats, &key, &wave];
    assert_eq!(prepare(&mut master, &all).done.len(), 18);

    let said = [
        (ids[0], What::Grid(Some(BY_HAND))),
        (ids[1], What::Key(Some(Key::new(9, false)))),
        (ids[2], What::Grid(None)),
        (ids[3], What::Grid(Some(BY_HAND))),
        (ids[3], What::Found(Field::Grid)),
        (ids[4], What::Key(None)),
    ];
    let said = said.map(|(id, what)| master.correct(id, what).unwrap());
    assert_eq!(said.map(|c| (c.count, c.by)), [1, 2, 3, 4, 5, 6].map(|count| (count, MAC)));

    // A new version of the beats, that finds something else for each song. Nothing else is made again.
    let better = Fake::beats(2, 99.5);
    let report = prepare(&mut master, &[&better, &key, &wave]);
    assert_eq!((report.done.len(), report.kept), (6, 12));
    assert_eq!([beats.asked(), better.asked(), key.asked(), wave.asked()], [6, 6, 6, 6]);
    drop(master);

    let mut master = Master::open(&folder.join("library.db"), MAC).unwrap();
    let library = master.library().unwrap();
    assert!(library.songs.iter().all(|song| song.found_grid.unwrap().bpm == 99.5 && song.grid_doubt));
    let shown = library.shown(&[]);
    let grid = shown[0].grid.unwrap();
    assert_eq!([grid.bpm, grid.first].map(f64::to_bits), [BY_HAND.bpm, BY_HAND.first].map(f64::to_bits));
    assert!(grid.bar && shown[0].grid_by_owner && !shown[0].grid_doubt && !shown[0].key_by_owner);
    assert_eq!((shown[1].key, shown[1].key_by_owner), (Some(Key::new(9, false)), true));
    assert_eq!((shown[2].grid, shown[2].grid_by_owner), (None, true));
    assert_eq!((shown[3].grid.unwrap().bpm, shown[3].grid_by_owner), (99.5, false));
    assert_eq!((shown[4].key, shown[4].key_by_owner), (None, true));
    assert!(!shown[5].grid_by_owner && !shown[5].key_by_owner);
    assert_eq!(master.history(ids[3], Field::Grid).unwrap(), said[3..5]);
    assert_eq!(master.history(ids[3], Field::Key).unwrap(), []);
    assert_eq!(master.library().unwrap().number, library.number + 1);
}

#[test]
fn sqlite_itself_protects_the_corrections() {
    let (folder, mut master, ids) = filled("triggers", 1);
    let said = master.correct(ids[0], What::Grid(Some(BY_HAND))).unwrap();
    let other = rusqlite::Connection::open(folder.join("library.db")).unwrap();
    for sql in [
        "DELETE FROM corrections",
        "UPDATE corrections SET bpm = 1",
        "REPLACE INTO corrections SELECT * FROM corrections",
        "REPLACE INTO corrections SELECT nr, id, field, found, 60, first, bar, tonic, minor, count, device, decoder
         FROM corrections",
    ] {
        let _ = other.execute(sql, []);
        assert_eq!(master.history(ids[0], Field::Grid).unwrap(), [said], "{sql}");
    }
}

#[test]
fn corrections_of_two_devices_settle_in_any_order() {
    let (_, mut master, ids) = filled("devices", 2);
    let mine = master.correct(ids[0], What::Grid(Some(BY_HAND))).unwrap();
    let theirs =
        |count, bpm| Correction { id: ids[0], what: What::Grid(Some(Grid { bpm, ..BY_HAND })), count, by: Device(2) };
    let (same, later) = (theirs(1, 100.0), theirs(9, 101.0));
    assert_eq!(master.take(&[later, same, later, mine]).unwrap(), [later, same]);
    assert_eq!(master.take(&[same, later]).unwrap(), []);
    assert_eq!(master.history(ids[0], Field::Grid).unwrap(), [mine, same, later]);
    assert_eq!(master.library().unwrap().shown(&[])[0].grid.unwrap().bpm, 101.0);
    // The next one of the Mac wins over everything that it has seen, for any song.
    assert_eq!(master.correct(ids[1], What::Key(None)).unwrap().count, 10);
    // A song that the Mac has never seen. The correction waits for it.
    let unknown = Correction { id: AudioId([7; 16]), ..later };
    assert_eq!(master.take(&[unknown]).unwrap(), [unknown]);
    assert!(master.library().unwrap().corrections.contains(&unknown));
    for bpm in [f64::NAN, 0.0, 1001.0] {
        assert!(master.correct(ids[0], What::Grid(Some(Grid { bpm, ..BY_HAND }))).is_err());
    }
}

#[test]
fn files_can_move_vanish_and_come_back() {
    let (folder, mut master, ids) = filled("moves", 4);
    let music = folder.join("music");
    let beats = Fake::beats(1, 120.0);
    prepare(&mut master, &[&beats]);
    let said = master.correct(ids[0], What::Grid(Some(BY_HAND))).unwrap();
    assert_eq!(beats.asked(), 4);

    std::fs::rename(music.join("000.wav"), music.join("renamed.wav")).unwrap();
    std::fs::create_dir(music.join("deep")).unwrap();
    std::fs::rename(music.join("001.wav"), music.join("deep/001.wav")).unwrap();
    std::fs::rename(music.join("002.wav"), folder.join("away.wav")).unwrap();
    std::fs::copy(music.join("003.wav"), music.join("copy of 003.wav")).unwrap();
    let scan = master.scan(&music).unwrap();
    assert_eq!((scan.new, scan.gone), (vec![], vec![ids[2]]));
    assert_eq!(scan.moved.len(), 2);
    assert!(scan.moved.contains(&ids[0]) && scan.moved.contains(&ids[1]));
    let library = master.library().unwrap();
    assert_eq!(library.songs.len(), 3);
    assert_eq!(song(&library, ids[0]).place, "renamed.wav");
    assert_eq!(song(&library, ids[1]).place, "deep/001.wav");
    assert_eq!(song(&library, ids[3]).place, "003.wav");
    // Nothing is known less, also while the file is gone.
    assert!(master.wave(ids[2]).unwrap().is_none());
    let gone = master.correct(ids[2], What::Key(None)).unwrap();
    assert!(master.library().unwrap().corrections.contains(&gone));

    std::fs::rename(folder.join("away.wav"), music.join("back.wav")).unwrap();
    std::fs::remove_file(music.join("003.wav")).unwrap();
    let scan = master.scan(&music).unwrap();
    assert_eq!((scan.new, scan.moved, scan.gone), (vec![], vec![ids[2]], vec![]));
    let report = prepare(&mut master, &[&beats]);
    assert_eq!((report.done.len(), report.kept, beats.asked()), (0, 4, 0));
    let library = master.library().unwrap();
    assert_eq!(song(&library, ids[3]).place, "copy of 003.wav");
    assert_eq!(library.shown(&[])[0].grid, Some(BY_HAND));
    assert_eq!(master.history(ids[0], Field::Grid).unwrap(), [said]);
    // Nothing changed since the last time.
    let scan = master.scan(&music).unwrap();
    assert_eq!((scan.new, scan.moved, scan.gone, scan.unreadable), (vec![], vec![], vec![], vec![]));
}

#[test]
fn two_folders_can_hold_files_with_the_same_name() {
    let (folder, mut master, ids) = filled("folders", 2);
    put(&folder, "other/000.WAV", &wav(10));
    let scan = master.scan(&folder.join("other")).unwrap();
    assert_eq!((scan.new.len(), scan.gone.len()), (1, 0), "the first folder isn't gone");
    let places: Vec<String> = master.library().unwrap().songs.into_iter().map(|song| song.place).collect();
    assert_eq!(places, ["000.wav", "001.wav", "2/000.WAV"]);
    // From one folder to the other.
    std::fs::rename(folder.join("music/001.wav"), folder.join("other/001.wav")).unwrap();
    assert_eq!(master.scan(&folder.join("other")).unwrap().moved, [ids[1]]);
    assert!(master.scan(&folder.join("nothing")).is_err());
    assert_eq!(master.library().unwrap().songs.len(), 3);
}

#[test]
fn a_file_with_other_music_under_the_old_name_is_another_song() {
    let (folder, mut master, ids) = filled("replaced", 1);
    let beats = Fake::beats(1, 120.0);
    prepare(&mut master, &[&beats]);
    master.correct(ids[0], What::Grid(Some(BY_HAND))).unwrap();
    put(&folder, "music/000.wav", &wav(50));
    // Before anybody looked again: the answer would belong to the wrong song, so there is none.
    let report = prepare(&mut master, &[&Fake::beats(2, 130.0)]);
    assert_eq!((report.done.len(), report.failed.len()), (0, 1));
    let scan = master.scan(&folder.join("music")).unwrap();
    assert_eq!((scan.new.len(), &scan.gone), (1, &ids));
    let library = master.library().unwrap();
    assert_eq!(library.shown(&[])[0].grid, None);
    // Same name, same length, no artist: maybe the same music. The program only says so.
    assert_eq!(master.look_alikes(scan.new[0]).unwrap(), ids);
}

#[test]
fn broken_files_and_broken_analysers_stop_nobody_else() {
    let folder = folder("broken");
    put(&folder, "music/empty.mp3", b"");
    put(&folder, "music/text.mp3", "Only a text. ".repeat(2000).as_bytes());
    put(&folder, "music/notes.txt", b"not listed");
    put(&folder, "music/._000.wav", b"not listed either");
    let mp3 = std::fs::read(engine_file("mp3_xing.mp3")).unwrap();
    put(&folder, "music/cut.mp3", &mp3[..mp3.len() / 2]);
    put(&folder, "music/cut.wav", &wav(9)[..5000]);
    for number in 0..5 {
        put(&folder, &format!("music/{number}.wav"), &wav(number));
    }
    let mut master = Master::open(&folder.join("library.db"), MAC).unwrap();
    let scan = master.scan(&folder.join("music")).unwrap();
    let bad: Vec<_> = scan.unreadable.iter().map(|(path, _)| path.file_name().unwrap().to_str().unwrap()).collect();
    assert_eq!(bad, ["empty.mp3", "text.mp3"]);
    assert_eq!(scan.new.len(), 7);

    let panics = |version| {
        Fake::new("beats", version, |track| {
            assert!(track.len() != Some(4410), "I don't like this one");
            Ok(Answer::Grid { grid: None, doubt: false })
        })
    };
    let (first, wrong) = (panics(1), Fake::beats(3, f64::INFINITY));
    let wave = Fake::wave(1);
    let report = prepare(&mut master, &[&first, &wave]);
    assert_eq!((report.done.len(), report.failed.len()), (7 + 2, 5));
    assert!(report.failed.iter().all(|(_, name, why)| name == "beats" && why.contains("I don't like this one")));
    // It isn't tried again, until there is another version or the owner asks for it.
    first.asked();
    assert_eq!(prepare(&mut master, &[&first, &wave]).failed.len(), 0);
    assert_eq!(first.asked(), 0);
    assert_eq!(prepare(&mut master, &[&panics(2), &wave]).failed.len(), 5);
    master.forget_failures().unwrap();
    let last = panics(2);
    assert_eq!(prepare(&mut master, &[&last, &wave]).failed.len(), 5);
    assert_eq!(last.asked(), 5);
    assert_eq!(prepare(&mut master, &[&wrong]).failed.len(), 7);
    // The older answers of the two others still count.
    assert_eq!(master.library().unwrap().songs.len(), 7);
}

/// A file that has the start of music, but nothing that can be unpacked.
#[test]
fn a_song_that_cant_be_unpacked_fails_for_all_analysers() {
    let (folder, mut master, _) = filled("unpack", 1);
    let mut alac = std::fs::read(engine_file("alac_s16.m4a")).unwrap();
    let name = alac.windows(4).rposition(|name| name == b"alac").unwrap();
    // More bits for each number than there can be.
    alac[name + 13] = 200;
    put(&folder, "music/bad.m4a", &alac);
    let new = master.scan(&folder.join("music")).unwrap().new;
    assert_eq!(new.len(), 1);
    let (beats, wave) = (Fake::beats(1, 120.0), Fake::wave(1));
    let report = prepare(&mut master, &[&beats, &wave]);
    assert_eq!(report.done.len(), 2);
    let mut failed: Vec<_> = report.failed.iter().map(|(id, name, _)| (*id, name.as_str())).collect();
    failed.sort();
    assert_eq!(failed, [(new[0], "beats"), (new[0], "wave")], "{:?}", report.failed);
    assert_eq!(prepare(&mut master, &[&beats, &wave]).failed, []);
}

#[test]
fn stop_begins_no_new_song_and_loses_nothing() {
    let (_, mut master, ids) = filled("stop", 12);
    let stop = Arc::new(AtomicBool::new(false));
    let set = stop.clone();
    // It never looks at `stop`, and needs 2 seconds.
    let slow = Fake::new("beats", 1, move |_| {
        set.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_secs(2));
        Ok(Answer::Grid { grid: Some(BY_HAND), doubt: false })
    });
    let start = Instant::now();
    let mut told = Vec::new();
    let report = master.prepare(&[&slow, &Fake::key(1, 1)], 2, &stop, &mut |done, all| told.push((done, all))).unwrap();
    // 12 songs would take 12 seconds on 2 threads. Saving can wait for a busy disk.
    assert!(start.elapsed() < Duration::from_secs(6), "{:?}", start.elapsed());
    assert!(report.stopped && (1..=2).contains(&report.done.len()), "{report:?}");
    assert_eq!(told, [(0, 12)]);
    let fast = Fake::beats(1, 120.0);
    let key = Fake::key(1, 1);
    let rest = master.prepare(&[&fast, &key], 4, &AtomicBool::new(false), &mut |done, all| told.push((done, all)));
    let rest = rest.unwrap();
    assert_eq!((rest.kept, rest.done.len(), rest.stopped), (report.done.len(), 24 - report.done.len(), false));
    assert_eq!((fast.asked(), key.asked()), (12 - report.done.len(), 12));
    assert_eq!(told.last(), Some(&(12, 12)));
    let kept = master.library().unwrap().songs.iter().filter(|song| song.found_grid == Some(BY_HAND)).count();
    assert_eq!(kept, report.done.len());
    // A run that finds `stop` already true does nothing.
    let nothing = master.prepare(&[&Fake::key(2, 1)], 4, &AtomicBool::new(true), &mut |_, _| {}).unwrap();
    assert!(nothing.stopped && nothing.done.is_empty());
    assert_eq!(ids.len(), 12);
}

/// The most songs that are decoded at the same time.
#[test]
fn as_many_songs_at_once_as_threads() {
    let (_, mut master, _) = filled("threads", 9);
    let state = Arc::new((Mutex::new((0, 0)), Condvar::new()));
    let inside = state.clone();
    let together = Fake::new("beats", 1, move |_| {
        let (count, more) = &*inside;
        let mut now = count.lock().unwrap();
        now.0 += 1;
        now.1 = now.1.max(now.0);
        more.notify_all();
        // Waits until three are here, so that the test sees them together.
        let (mut now, _) = more.wait_timeout_while(now, Duration::from_secs(1), |now| now.1 < 3).unwrap();
        now.0 -= 1;
        Ok(Answer::Grid { grid: None, doubt: false })
    });
    assert_eq!(prepare(&mut master, &[&together]).done.len(), 9);
    assert_eq!(state.0.lock().unwrap().1, 3);
}

#[test]
fn another_decoder_makes_all_answers_again_and_names_the_corrected_songs() {
    let (folder, master, ids) = filled("decoder", 4);
    drop(master);
    let file = folder.join("library.db");
    let open = |decoder| Master::open_with_decoder(&file, MAC, decoder).unwrap();
    let mut master = open(1);
    let beats = Fake::beats(1, 120.0);
    prepare(&mut master, &[&beats]);
    master.correct(ids[1], What::Grid(Some(BY_HAND))).unwrap();
    master.correct(ids[2], What::Grid(None)).unwrap();
    master.correct(ids[3], What::Grid(None)).unwrap();
    master.correct(ids[3], What::Found(Field::Grid)).unwrap();
    assert_eq!(master.from_another_decoder().unwrap(), []);

    let mut master = open(2);
    let mut wanted = vec![ids[1], ids[2]];
    wanted.sort();
    assert_eq!(master.from_another_decoder().unwrap(), wanted);
    assert_eq!(master.library().unwrap().shown(&[])[1].grid, Some(BY_HAND));
    assert_eq!(master.library().unwrap().songs[0].found_grid.unwrap().bpm, 120.0);
    beats.asked();
    prepare(&mut master, &[&beats]);
    assert_eq!(beats.asked(), 4);
    // The owner has looked at it again.
    master.correct(ids[1], What::Grid(Some(BY_HAND))).unwrap();
    assert_eq!(master.from_another_decoder().unwrap(), [ids[2]]);
}

#[test]
fn another_encoding_is_another_song_that_is_found() {
    let folder = folder("encodings");
    for (from, to) in [("wav_s16.wav", "Song.wav"), ("flac_s16.flac", "Song.flac"), ("mono_s16.wav", "Other.wav")] {
        std::fs::create_dir_all(folder.join("music")).unwrap();
        std::fs::copy(engine_file(from), folder.join("music").join(to)).unwrap();
    }
    let mut master = Master::open(&folder.join("library.db"), MAC).unwrap();
    let new = master.scan(&folder.join("music")).unwrap().new;
    let [_, flac, wav] = new[..] else { panic!("{new:?}") };
    master.correct(wav, What::Grid(Some(BY_HAND))).unwrap();
    assert_eq!((master.look_alikes(flac).unwrap(), master.look_alikes(wav).unwrap()), (vec![wav], vec![flac]));
    assert_eq!(master.history(flac, Field::Grid).unwrap(), []);
    // Also when the old file is gone: this is when the owner needs it.
    std::fs::remove_file(folder.join("music/Song.wav")).unwrap();
    assert_eq!(master.scan(&folder.join("music")).unwrap().gone, [wav]);
    assert_eq!(master.look_alikes(flac).unwrap(), [wav]);
}

#[test]
fn a_file_of_another_program_is_left_alone() {
    let folder = folder("foreign");
    let text = put(&folder, "text.db", &b"This is not a library. ".repeat(100));
    assert!(Master::open(&text, MAC).is_err());
    assert_eq!(std::fs::read(&text).unwrap(), b"This is not a library. ".repeat(100));
    let other = folder.join("other.db");
    rusqlite::Connection::open(&other).unwrap().execute_batch("CREATE TABLE mail (text)").unwrap();
    assert!(Master::open(&other, MAC).is_err());
    assert!(Master::open(Path::new("/no/such/folder/library.db"), MAC).is_err());
}

#[test]
fn a_second_window_can_correct_during_a_run() {
    let (folder, mut master, ids) = filled("windows", 8);
    let file = folder.join("library.db");
    let slow = Fake::new("beats", 1, |_| {
        std::thread::sleep(Duration::from_millis(30));
        Ok(Answer::Grid { grid: None, doubt: false })
    });
    let counts = std::thread::scope(|scope| {
        let other = scope.spawn(|| {
            let mut other = Master::open(&file, MAC).unwrap();
            (0..40).map(|n| other.correct(ids[n % 8], What::Key(None)).unwrap().count).collect::<Vec<_>>()
        });
        assert_eq!(prepare(&mut master, &[&slow]).done.len(), 8);
        other.join().unwrap()
    });
    assert_eq!(counts, (1..=40).collect::<Vec<u64>>());
}
