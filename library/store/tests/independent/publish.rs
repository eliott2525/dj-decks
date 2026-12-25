//! Rules S1, S6 and S8 without any accident: what goes on the stick comes back, and nothing else happens.

use crate::common::{Files, Folder, Rng, add, clear, files, library, publish, put, said, seeds, times};
use decks_store::{Problem, corrections, read};
use decks_types::{Correction, Device, Field, Grid, Library, Stamp, What};
use std::collections::BTreeSet;
use std::fs::{self, Permissions};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

#[test]
fn it_gives_back_what_was_published() {
    for seed in seeds(0, 25) {
        let mut rng = Rng(seed);
        let stick = Folder::new("round");
        assert_eq!(read(&stick), Err(Problem::Nothing), "an empty stick");
        let mut number = 0;
        for _ in 0..4 {
            number += 1 + rng.next() % 3;
            let songs = *rng.pick(&[0, 0, 1, 3, 50, 400]);
            let new = library(&mut rng, number, songs);
            publish(&stick, &new).unwrap_or_else(|p| panic!(" seed {seed}: {p:?}"));
            for _ in 0..2 {
                let read = read(&stick).unwrap_or_else(|p| panic!(" seed {seed}: {p:?}"));
                assert!(read.library == new, " seed {seed}: another library with {songs} songs");
                assert!(!read.older, " seed {seed}: it is the newest one");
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
    let said = |count, by| said(id, What::Found(Field::Key), count, by);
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
        l.playlists = vec![decks_types::Playlist { name: "\0".into(), songs: vec![0; 70_000] }];
    });
    let mut wrong = vec![];
    for (name, library) in &odd {
        let stick = Folder::new("odd");
        match publish(&stick, library).and_then(|()| read(&stick)) {
            Ok(read) if read.library == *library && !read.older => {}
            Ok(_) => wrong.push(format!("{name}: another library")),
            Err(problem) => wrong.push(format!("{name}: {problem:?}")),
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
    for number in 1..6 {
        publish(&stick, &library(&mut rng, number, 20)).unwrap();
        for device in [1, 2, u32::MAX] {
            let what = What::Found(Field::Grid);
            add(&stick, &said(rng.id(), what, number, device)).unwrap();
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
    let stick = Folder::new("quiet");
    for number in 1..4 {
        publish(&stick, &library(&mut rng, number, 30)).unwrap();
    }
    add(&stick, &said(rng.id(), What::Key(None), 1, 9)).unwrap();
    let (bytes, when) = (files(&stick), times(&stick));
    read(&stick).unwrap();
    corrections::read(&stick).unwrap();
    assert!(files(&stick) == bytes, " wrote something");
    assert_eq!(times(&stick), when, " wrote something");
    // Damaged and empty sticks are not repaired by reading either.
    let mut damaged = bytes.clone();
    damaged.values_mut().flatten().for_each(|bytes| bytes.truncate(bytes.len() / 2));
    for broken in [damaged, Files::new()] {
        put(&stick, &broken);
        let when = times(&stick);
        let _ = (read(&stick), corrections::read(&stick));
        assert!(files(&stick) == broken, " wrote on a damaged stick");
        assert_eq!(times(&stick), when, " wrote on a damaged stick");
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
    let stick = Folder::new("locked");
    let old = library(&mut rng, 1, 30);
    let said = said(rng.id(), What::Key(None), 1, 9);
    publish(&stick, &old).unwrap();
    add(&stick, &said).unwrap();
    allow(&stick, false);
    if fs::write(stick.join("try"), "").is_ok() {
        allow(&stick, true);
        return; // The administrator may write everywhere, so there is nothing to test.
    }
    let before = read(&stick);
    let refused = publish(&stick, &library(&mut rng, 2, 30));
    let added = add(&stick, &crate::common::said(said.id, said.what, 2, 9));
    let cleared = clear(&stick, Device(9), std::slice::from_ref(&said));
    let after = (read(&stick), corrections::read(&stick));
    allow(&stick, true);
    assert!(before.as_ref().is_ok_and(|read| read.library == old && !read.older), "{before:?}");
    assert!(matches!(refused, Err(Problem::Stick(_))), "{refused:?}");
    assert!(matches!(added, Err(Problem::Stick(_))), "{added:?}");
    assert!(matches!(cleared, Err(Problem::Stick(_))), "{cleared:?}");
    assert!(after.0.is_ok_and(|read| read.library == old), "");
    assert_eq!(after.1.unwrap().all, [said]);
}

/// `Problem::Stick` is for a stick that is gone. On a Mac, making its folder again would write to the Mac's own disk.
#[test]
fn a_stick_that_is_gone() {
    let mut rng = Rng(27);
    let folder = Folder::new("gone");
    let stick = folder.join("STICK");
    let said = said(rng.id(), What::Key(None), 1, 9);
    let refused = publish(&stick, &library(&mut rng, 1, 3));
    assert!(matches!(refused, Err(Problem::Stick(_))), "{refused:?}");
    assert!(!stick.exists(), " made the folder of the stick");
    let refused = add(&stick, &said);
    assert!(matches!(refused, Err(Problem::Stick(_))), "{refused:?}");
    assert!(!stick.exists(), "`add` made the folder of the stick");
}

/// The same for reading: "there is no library on this stick" would be wrong.
#[test]
fn reading_a_stick_that_is_gone() {
    let stick = Folder::new("gone").join("STICK");
    let read = read(&stick);
    assert!(matches!(read, Err(Problem::Stick(_))), "{read:?}");
    let read = corrections::read(&stick);
    assert!(matches!(read, Err(Problem::Stick(_))), "{read:?}");
}

/// A Mac writes such files on every FAT32 and exFAT stick by itself.
#[test]
fn files_of_the_mac_change_nothing() {
    let mut rng = Rng(30);
    let stick = Folder::new("mac");
    let mut new = library(&mut rng, 1, 5);
    let said = said(rng.id(), What::Key(None), 1, 9);
    for number in 1..4 {
        new = library(&mut rng, number, 5);
        publish(&stick, &new).unwrap();
    }
    add(&stick, &said).unwrap();
    for (name, bytes) in files(&stick) {
        let path = stick.join(&name);
        let last = name.file_name().unwrap().to_str().unwrap();
        fs::write(path.with_file_name(format!("._{last}")), b"\0\x05\x16\x07\0\x02\0\0Mac OS X").unwrap();
        if bytes.is_none() {
            fs::write(path.join(".DS_Store"), b"\0\0\0\x01Bud1").unwrap();
        }
    }
    let now = read(&stick).unwrap();
    assert!(now.library == new && !now.older);
    let there = corrections::read(&stick).unwrap();
    assert_eq!((there.all, there.damaged), (vec![said], 0));
    let next = library(&mut rng, 9, 5);
    publish(&stick, &next).unwrap();
    assert!(read(&stick).unwrap().library == next);
}

/// Rules C6 and C7: it makes no difference whether a correction is in the library already.
#[test]
fn a_correction_shows_the_same_from_both_places() {
    for seed in seeds(20, 200) {
        let mut rng = Rng(seed);
        let mut base = library(&mut rng, 1, 6);
        let mut all: Vec<Correction> = vec![];
        for count in 1..=rng.below(30) as u64 {
            let id = rng.pick(&base.songs).id;
            for by in 1..=1 + rng.below(2) as u32 {
                let what = crate::common::what(&mut rng);
                let old = all.iter().filter(|c| c.id == id && c.what.field() == what.field());
                let replaces = old.map(|c| c.stamp).filter(|_| rng.chance(70)).take(16).collect();
                all.push(Correction { replaces, ..said(id, what, count, by) });
            }
        }
        // The plain rule: nobody replaces it, and then the largest count, and then the largest device.
        let heads = |id, field| -> Vec<&Correction> {
            let same: Vec<_> = all.iter().filter(|c| c.id == id && c.what.field() == field).collect();
            let replaced = |c: &Correction| same.iter().any(|other| other.replaces.contains(&c.stamp));
            let mut heads: Vec<_> = same.iter().copied().filter(|c| !replaced(c)).collect();
            heads.sort_by_key(|c| std::cmp::Reverse((c.stamp.count, c.stamp.by.0)));
            heads
        };
        for _ in 0..4 {
            let (inside, outside): (Vec<_>, Vec<_>) = all.iter().cloned().partition(|_| rng.chance(50));
            // Not only the heads of these: one that is replaced can itself replace one that comes from outside.
            base.corrections = inside;
            let stick = Folder::new("both");
            publish(&stick, &base).unwrap();
            let shown = read(&stick).unwrap().library.shown(&outside);
            for (song, shown) in base.songs.iter().zip(shown) {
                let (grids, keys) = (heads(song.id, Field::Grid), heads(song.id, Field::Key));
                let grid = match grids.first().map(|c| c.what) {
                    Some(What::Grid(grid)) => grid,
                    _ => song.found_grid,
                };
                let key = match keys.first().map(|c| c.what) {
                    Some(What::Key(key)) => key,
                    _ => song.found_key,
                };
                assert_eq!((shown.grid, shown.key), (grid, key), "seed {seed}");
                let disagree = |heads: &[&Correction]| heads.iter().any(|c| c.what != heads[0].what);
                assert_eq!((shown.grid_disagrees, shown.key_disagrees), (disagree(&grids), disagree(&keys)));
            }
        }
    }
}

/// Rule C9: what no deck could use never comes on a stick.
#[test]
fn impossible_corrections_are_refused() {
    let mut rng = Rng(9);
    let grid = |bpm, first| What::Grid(Some(Grid { bpm, first, bar: true }));
    let id = rng.id();
    let stamp = Stamp { count: 1, by: Device(1) };
    let mut wrong: Vec<Correction> =
        [grid(0.0, 0.0), grid(1000.1, 0.0), grid(f64::NAN, 0.0), grid(120.0, -0.1), grid(120.0, f64::INFINITY)]
            .into_iter()
            .chain([What::Key(Some(decks_types::Key { tonic: 12, minor: false }))])
            .map(|what| said(id, what, 1, 1))
            .collect();
    wrong.push(Correction { replaces: vec![stamp; 17], ..said(id, What::Key(None), 2, 1) });
    let stick = Folder::new("impossible");
    for one in wrong {
        assert!(matches!(add(&stick, &one), Err(Problem::Stick(_))), "{one:?}");
        let with = Library { corrections: vec![one.clone()], ..library(&mut rng, 1, 1) };
        assert!(matches!(publish(&stick, &with), Err(Problem::Stick(_))), "{one:?}");
    }
    for (number, stick_number) in [(0, 1), (1, 0)] {
        let without = Library { stick: stick_number, ..library(&mut rng, number, 1) };
        assert!(matches!(publish(&stick, &without), Err(Problem::Stick(_))));
    }
    assert!(files(&stick).is_empty(), "something was written");
}
