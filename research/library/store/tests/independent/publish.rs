//! Rules 26 to 30 without any accident: what goes on the stick comes back, and nothing else happens.

use crate::common::{Files, Folder, Rng, files, library, put, seeds, times};
use library_store::{Problem, corrections, shelves};
use library_types::{Correction, Device, Field, Grid, Library, What};
use std::collections::BTreeSet;
use std::fs::{self, Permissions};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

#[test]
fn every_way_gives_back_what_was_published() {
    for (way, shelf) in shelves().iter().enumerate() {
        for seed in seeds(way as u64, 25) {
            let mut rng = Rng(seed);
            let stick = Folder::new("round");
            assert_eq!(shelf.read(&stick), Err(Problem::Nothing), "{}: an empty stick", shelf.name());
            let mut number = 0;
            for _ in 0..4 {
                number += 1 + rng.next() % 3;
                let songs = *rng.pick(&[0, 0, 1, 3, 50, 400]);
                let new = library(&mut rng, number, songs);
                shelf.publish(&stick, &new).unwrap_or_else(|p| panic!("{} seed {seed}: {p:?}", shelf.name()));
                for _ in 0..2 {
                    let read = shelf.read(&stick).unwrap_or_else(|p| panic!("{} seed {seed}: {p:?}", shelf.name()));
                    assert!(read.library == new, "{} seed {seed}: another library with {songs} songs", shelf.name());
                    assert!(!read.older, "{} seed {seed}: it is the newest one", shelf.name());
                }
            }
        }
    }
}

fn with_one_song() -> Library {
    let mut rng = Rng(3);
    Library { corrections: vec![], playlists: vec![], ..library(&mut rng, 1, 1) }
}

/// The limits of the types, one at a time.
#[test]
fn odd_numbers_come_back() {
    let base = with_one_song();
    let id = base.songs[0].id;
    let said = |count, by| Correction { id, what: What::Found(Field::Key), count, by: Device(by) };
    let mut odd: Vec<(&str, Library)> = vec![];
    let mut add = |name, change: &dyn Fn(&mut Library)| {
        let mut library = base.clone();
        change(&mut library);
        odd.push((name, library));
    };
    for (name, bpm, first) in
        [("tempo 1", 1.0, 0.0), ("tempo 1000", 1000.0, 1e9), ("a fraction", 1.0 + f64::EPSILON, 5e-324)]
    {
        add(name, &move |l| l.songs[0].found_grid = Some(Grid { bpm, first, bar: false }));
    }
    add("no grid, no key", &|l| (l.songs[0].found_grid, l.songs[0].found_key) = (None, None));
    add("the last day", &|l| l.songs[0].added = u32::MAX);
    add("the largest device", &move |l| l.corrections = vec![said(1, u32::MAX)]);
    add("the largest count of i64", &move |l| l.corrections = vec![said(i64::MAX as u64, 1)]);
    add("the largest count", &move |l| l.corrections = vec![said(u64::MAX, 1)]);
    add("the largest number", &|l| l.number = u64::MAX);
    add("no names", &|l| {
        let song = &mut l.songs[0];
        (song.title, song.artist, song.album, song.genre) = Default::default();
    });
    add("a zero byte", &|l| l.songs[0].title = "a\0b\0".into());
    add("lines", &|l| l.songs[0].title = "a\r\nb\u{2028}\u{feff}\t".into());
    add("a long name", &|l| l.songs[0].album = "é".repeat(100_000));
    add("a long playlist", &|l| {
        l.playlists = vec![library_types::Playlist { name: "\0".into(), songs: vec![0; 70_000] }];
    });
    let mut wrong = vec![];
    for shelf in shelves() {
        for (name, library) in &odd {
            let stick = Folder::new("odd");
            match shelf.publish(&stick, library).and_then(|()| shelf.read(&stick)) {
                Ok(read) if read.library == *library && !read.older => {}
                Ok(_) => wrong.push(format!("{}: {name}: another library", shelf.name())),
                Err(problem) => wrong.push(format!("{}: {name}: {problem:?}", shelf.name())),
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn music(stick: &Path) -> Files {
    fs::create_dir_all(stick.join("Music/Zorvane")).unwrap();
    fs::write(stick.join("Music/Zorvane/one.mp3"), [1, 2, 3]).unwrap();
    fs::write(stick.join("library.db"), "not ours").unwrap();
    files(stick)
}

/// Rules 26 and 30: one folder, music untouched, names that FAT32 can hold and tell apart, no links.
#[test]
fn only_the_folder_decks_is_used() {
    let mut rng = Rng(26);
    let stick = Folder::new("top");
    let before = music(&stick);
    let shelf = &shelves()[0];
    for number in 1..6 {
        shelf.publish(&stick, &library(&mut rng, number, 20)).unwrap();
        for device in [1, 2, u32::MAX] {
            let what = What::Found(Field::Grid);
            corrections::add(&stick, &Correction { id: rng.id(), what, count: number, by: Device(device) }).unwrap();
        }
        let after = files(&stick);
        let mut names = BTreeSet::new();
        for (name, bytes) in &after {
            assert!(name.starts_with("DECKS") || before.get(name) == Some(bytes), "{name:?} was touched");
            assert!(names.insert(name.to_str().unwrap().to_lowercase()), "{name:?} is there twice for FAT32");
            let last = name.file_name().unwrap().to_str().unwrap();
            assert!(!last.contains(['"', '*', ':', '<', '>', '?', '\\', '|']) && !last.ends_with(['.', ' ']), "{last}");
            let there = fs::symlink_metadata(stick.join(name)).unwrap();
            assert!(!there.is_symlink() && (there.is_dir() || there.nlink() == 1), "{name:?} is a link");
        }
        assert!(before.keys().all(|name| after.contains_key(name)));
    }
}

/// Rule 29. The corrections are read by the same player, so they count too.
#[test]
fn reading_never_writes() {
    let mut rng = Rng(29);
    for shelf in shelves() {
        let stick = Folder::new("quiet");
        for number in 1..4 {
            shelf.publish(&stick, &library(&mut rng, number, 30)).unwrap();
        }
        corrections::add(&stick, &Correction { id: rng.id(), what: What::Key(None), count: 1, by: Device(9) }).unwrap();
        let (bytes, when) = (files(&stick), times(&stick));
        shelf.read(&stick).unwrap();
        corrections::read(&stick).unwrap();
        assert!(files(&stick) == bytes, "{} wrote something", shelf.name());
        assert_eq!(times(&stick), when, "{} wrote something", shelf.name());
        // Damaged and empty sticks are not repaired by reading either.
        let mut damaged = bytes.clone();
        damaged.values_mut().flatten().for_each(|bytes| bytes.truncate(bytes.len() / 2));
        for broken in [damaged, Files::new()] {
            put(&stick, &broken);
            let when = times(&stick);
            let _ = (shelf.read(&stick), corrections::read(&stick));
            assert!(files(&stick) == broken, "{} wrote on a damaged stick", shelf.name());
            assert_eq!(times(&stick), when, "{} wrote on a damaged stick", shelf.name());
        }
    }
}

fn allow(stick: &Path, write: bool) {
    let mut all: Vec<_> = files(stick).into_iter().collect();
    all.push(Default::default());
    all.sort_by_key(|(name, _)| if write { name.as_os_str().len() } else { usize::MAX - name.as_os_str().len() });
    for (name, bytes) in all {
        let is_file = bytes.is_some_and(|_| name != Path::new(""));
        let mode = match (is_file, write) {
            (true, true) => 0o644,
            (true, false) => 0o444,
            (false, true) => 0o755,
            (false, false) => 0o555,
        };
        fs::set_permissions(stick.join(name), Permissions::from_mode(mode)).unwrap();
    }
}

/// Rule 29, and a stick with its lock on: reading works, writing says why it doesn't, and nothing is lost.
#[test]
fn a_stick_that_cant_be_written_to() {
    let mut rng = Rng(290);
    for shelf in shelves() {
        let stick = Folder::new("locked");
        let old = library(&mut rng, 1, 30);
        let said = Correction { id: rng.id(), what: What::Key(None), count: 1, by: Device(9) };
        shelf.publish(&stick, &old).unwrap();
        corrections::add(&stick, &said).unwrap();
        allow(&stick, false);
        if fs::write(stick.join("try"), "").is_ok() {
            allow(&stick, true);
            return; // The administrator may write everywhere, so there is nothing to test.
        }
        let read = shelf.read(&stick);
        let refused = shelf.publish(&stick, &library(&mut rng, 2, 30));
        let add = corrections::add(&stick, &Correction { count: 2, ..said });
        let clear = corrections::clear(&stick, Device(9), &[said]);
        let after = (shelf.read(&stick), corrections::read(&stick));
        allow(&stick, true);
        assert!(read.as_ref().is_ok_and(|read| read.library == old && !read.older), "{}: {read:?}", shelf.name());
        assert!(matches!(refused, Err(Problem::Stick(_))), "{}: {refused:?}", shelf.name());
        assert!(matches!(add, Err(Problem::Stick(_))), "{add:?}");
        assert!(matches!(clear, Err(Problem::Stick(_))), "{clear:?}");
        assert!(after.0.is_ok_and(|read| read.library == old), "{}", shelf.name());
        assert_eq!(after.1.unwrap().all, [said]);
    }
}

/// `Problem::Stick` is for a stick that is gone. On a Mac, making its folder again would write to the Mac's own disk.
#[test]
fn a_stick_that_is_gone() {
    let mut rng = Rng(27);
    let folder = Folder::new("gone");
    let stick = folder.join("STICK");
    let said = Correction { id: rng.id(), what: What::Key(None), count: 1, by: Device(9) };
    for shelf in shelves() {
        let refused = shelf.publish(&stick, &library(&mut rng, 1, 3));
        assert!(matches!(refused, Err(Problem::Stick(_))), "{}: {refused:?}", shelf.name());
        assert!(!stick.exists(), "{} made the folder of the stick", shelf.name());
    }
    let refused = corrections::add(&stick, &said);
    assert!(matches!(refused, Err(Problem::Stick(_))), "{refused:?}");
    assert!(!stick.exists(), "`add` made the folder of the stick");
}

/// The same for reading: "there is no library on this stick" would be wrong.
#[test]
fn reading_a_stick_that_is_gone() {
    let stick = Folder::new("gone").join("STICK");
    let read = shelves()[0].read(&stick);
    assert!(matches!(read, Err(Problem::Stick(_))), "{read:?}");
    let read = corrections::read(&stick);
    assert!(matches!(read, Err(Problem::Stick(_))), "{read:?}");
}

/// A Mac writes such files on every FAT32 and exFAT stick by itself.
#[test]
fn files_of_the_mac_change_nothing() {
    let mut rng = Rng(30);
    let shelf = &shelves()[0];
    let stick = Folder::new("mac");
    let mut new = library(&mut rng, 1, 5);
    let said = Correction { id: rng.id(), what: What::Key(None), count: 1, by: Device(9) };
    for number in 1..4 {
        new = library(&mut rng, number, 5);
        shelf.publish(&stick, &new).unwrap();
    }
    corrections::add(&stick, &said).unwrap();
    for (name, bytes) in files(&stick) {
        let path = stick.join(&name);
        let last = name.file_name().unwrap().to_str().unwrap();
        fs::write(path.with_file_name(format!("._{last}")), b"\0\x05\x16\x07\0\x02\0\0Mac OS X").unwrap();
        if bytes.is_none() {
            fs::write(path.join(".DS_Store"), b"\0\0\0\x01Bud1").unwrap();
        }
    }
    let read = shelf.read(&stick).unwrap();
    assert!(read.library == new && !read.older);
    let read = corrections::read(&stick).unwrap();
    assert_eq!((read.all, read.damaged), (vec![said], 0));
    let next = library(&mut rng, 9, 5);
    shelf.publish(&stick, &next).unwrap();
    assert!(shelf.read(&stick).unwrap().library == next);
}

/// Rule 33: it makes no difference whether a correction is in the library already.
#[test]
fn a_correction_shows_the_same_from_both_places() {
    for seed in seeds(20, 200) {
        let mut rng = Rng(seed);
        let mut base = library(&mut rng, 1, 6);
        let mut all = vec![];
        for count in 1..=rng.below(30) as u64 {
            let id = rng.pick(&base.songs).id;
            for by in 1..=1 + rng.below(2) as u32 {
                all.push(Correction { id, what: crate::common::what(&mut rng), count, by: Device(by) });
            }
        }
        // The plain rule 24: the largest count, then the largest device.
        let wins = |id, field| {
            let mut best: Option<Correction> = None;
            for c in all.iter().filter(|c| c.id == id && c.what.field() == field) {
                if best.is_none_or(|b| c.count > b.count || (c.count == b.count && c.by.0 > b.by.0)) {
                    best = Some(*c);
                }
            }
            best.map(|c| c.what)
        };
        let mut shown = vec![];
        for _ in 0..4 {
            let (inside, outside): (Vec<_>, Vec<_>) = all.iter().partition(|_| rng.chance(50));
            base.corrections = library_types::settle(inside).into_values().collect();
            let stick = Folder::new("both");
            shelves()[0].publish(&stick, &base).unwrap();
            shown.push(shelves()[0].read(&stick).unwrap().library.shown(&outside));
        }
        for shown in &shown {
            for (song, shown) in base.songs.iter().zip(shown) {
                let grid = match wins(song.id, Field::Grid) {
                    Some(What::Grid(grid)) => grid,
                    _ => song.found_grid,
                };
                let key = match wins(song.id, Field::Key) {
                    Some(What::Key(key)) => key,
                    _ => song.found_key,
                };
                assert_eq!((shown.grid, shown.key), (grid, key), "seed {seed}");
            }
        }
    }
}
