//! Rules P4 to P10: the playlists that the owner makes. And of M3, what a backup does with them.

use crate::common::{Fake, Short, folder, prepare, put, wav};
use decks_home::{Edit, Home, Kind, ListId, OwnList, Problem};
use decks_types::{AudioId, Grid, What};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn filled(name: &str, count: u32) -> (PathBuf, Home, Vec<AudioId>) {
    let folder = folder(name);
    for number in 0..count {
        put(&folder, &format!("music/{number}.wav"), &wav(number));
    }
    let mut home = Home::open(&folder.join("library")).unwrap();
    let ids = home.look(&folder.join("music")).unwrap().new;
    (folder, home, ids)
}

fn list(home: &Home, id: ListId) -> OwnList {
    home.own_lists().unwrap().into_iter().find(|list| list.id == id).unwrap()
}

fn songs(home: &Home, id: ListId) -> Vec<AudioId> {
    list(home, id).items.iter().map(|item| item.song).collect()
}

fn numbers(home: &Home, id: ListId) -> Vec<u32> {
    list(home, id).items.iter().map(|item| item.number).collect()
}

fn names(home: &Home) -> Vec<String> {
    home.own_lists().unwrap().into_iter().map(|list| list.name).collect()
}

/// Every row as it is in the file.
fn rows(library: &Path) -> Vec<Vec<rusqlite::types::Value>> {
    let db = rusqlite::Connection::open(library.join("library.sqlite")).unwrap();
    let mut all = db.prepare("SELECT * FROM own_lists ORDER BY id").unwrap();
    let row = |row: &rusqlite::Row| (0..8).map(|n| row.get(n)).collect();
    all.query_map([], row).unwrap().map(Result::unwrap).collect()
}

#[test]
fn an_order_stays_after_closing() {
    let (folder, mut home, ids) = filled("own order", 5);
    let (warm, _) = home.make_list("Warm-up", &ids[..3]).unwrap();
    let (peak, _) = home.make_list("Peak time", &[]).unwrap();
    home.add_to_list(peak, &[ids[4], ids[3], ids[0]], None, false).unwrap();
    let [first, second, third] = numbers(&home, warm)[..] else { panic!() };
    home.move_in_list(warm, &[third], Some(first)).unwrap();
    home.place_list(peak, Some(warm)).unwrap();

    let mut home = Home::open(&folder.join("library")).unwrap();
    assert_eq!(names(&home), ["Peak time", "Warm-up"]);
    assert_eq!(songs(&home, warm), [ids[2], ids[0], ids[1]]);
    assert_eq!(songs(&home, peak), [ids[4], ids[3], ids[0]]);

    // Several places move together, in the order that they have now, however they are named.
    home.move_in_list(warm, &[second, third], Some(second)).unwrap();
    assert_eq!(
        numbers(&home, warm),
        [first, third, second],
        "before one that moves along is before the next that stays"
    );
    home.move_in_list(warm, &[second, first], None).unwrap();
    assert_eq!(numbers(&home, warm), [third, first, second]);
    // A number is never used again.
    home.take_from_list(warm, &[second]).unwrap();
    home.add_to_list(warm, &[ids[1]], Some(first), false).unwrap();
    assert_eq!(numbers(&home, warm), [third, 4, first]);
    let before = rows(&folder.join("library"));
    for wrong in [
        home.move_in_list(warm, &[second], None),
        home.move_in_list(warm, &[first], Some(second)),
        home.take_from_list(warm, &[first, second]),
        home.add_to_list(warm, &[ids[4]], Some(99), false),
        home.add_to_list(warm, &[AudioId([7; 16])], None, false),
        home.rename_list(ListId([7; 16]), "Other"),
        home.place_list(warm, Some(ListId([7; 16]))),
    ] {
        wrong.unwrap_err();
    }
    assert_eq!(rows(&folder.join("library")), before, "a refused command changes nothing");
}

#[test]
fn a_song_is_there_twice_only_when_the_owner_wants_it() {
    let (folder, mut home, ids) = filled("own twice", 3);
    let (id, _) = home.make_list("Set", &[]).unwrap();
    home.add_to_list(id, &[ids[0], ids[0], ids[1]], None, false).unwrap();
    assert!(home.add_to_list(id, &ids[..2], None, false).unwrap().is_empty());
    home.add_to_list(id, &[ids[2], ids[0]], Some(1), false).unwrap();
    assert_eq!(songs(&home, id), [ids[2], ids[0], ids[1]]);
    home.add_to_list(id, &[ids[0]], None, true).unwrap();
    assert_eq!(songs(&home, id), [ids[2], ids[0], ids[1], ids[0]]);
    // One of the two goes.
    let first = numbers(&home, id)[1];
    home.take_from_list(id, &[first]).unwrap();
    assert_eq!(songs(&home, id), [ids[2], ids[1], ids[0]]);
    drop(folder);
}

#[test]
fn names_are_clean_and_different() {
    let (folder, mut home, ids) = filled("own names", 1);
    put(&folder, "music/Peak/a.wav", &wav(50));
    put(&folder, "music/Peak.m3u8", b"0.wav\n");
    home.look(&folder.join("music")).unwrap();
    let make = |home: &mut Home, name: &str| home.make_list(name, &ids).unwrap().0;
    let peak = make(&mut home, "  Peak\n");
    let other = make(&mut home, "peak");
    make(&mut home, "Cafe\u{301}  del   Mar");
    assert_eq!(names(&home), ["Peak", "peak (2)", "Café del Mar"]);
    home.rename_list(other, "PEAK").unwrap_err();
    home.rename_list(peak, "PEAK").unwrap();
    home.rename_list(peak, "Peak").unwrap();
    // Signs that nobody sees don't make two names different.
    for (hidden, name) in [("Pe\u{200b}ak\u{feff}", "Peak (3)"), ("Cafe\u{200b}\u{301} del Mar", "Café del Mar (2)")] {
        let hidden = make(&mut home, hidden);
        assert_eq!(list(&home, hidden).name, name);
        home.delete_list(hidden).unwrap();
    }
    // A name that is as long as it can be still finds room for a number.
    let long = "é".repeat(200);
    for name in [long.clone(), "é".repeat(196) + " (2)"] {
        let id = make(&mut home, &long);
        assert_eq!(names(&home).last(), Some(&name), "{id}");
    }
    for list in home.own_lists().unwrap().split_off(3) {
        home.delete_list(list.id).unwrap();
    }
    for wrong in ["", " \n", "\u{200b}", &"x".repeat(201)] {
        home.make_list(wrong, &[]).unwrap_err();
        home.rename_list(peak, wrong).unwrap_err();
    }
    // Those of folders and M3U files make room, and come after the owner's.
    let lists = home.lists().unwrap();
    let all: Vec<_> = lists.iter().map(|list| (list.name.as_str(), &list.kind)).collect();
    let music = folder.join("music");
    assert_eq!(
        all[2..],
        [
            ("Café del Mar", all[2].1),
            ("Peak (2)", &Kind::Folder(music.join("Peak"))),
            ("Peak (3)", &Kind::File(music.join("Peak.m3u8")))
        ]
    );
    assert_eq!(all[0], ("Peak", &Kind::Own(peak)));
    // A stick has the same names in the same order.
    let on_stick: Vec<String> = home.library().playlists.into_iter().map(|list| list.name).collect();
    assert_eq!(on_stick, lists.iter().map(|list| list.name.clone()).collect::<Vec<_>>());
    let only = home.pack(Some(&["Peak".into()])).unwrap().library;
    assert_eq!((only.songs.len(), only.playlists.len()), (1, 1));
}

#[test]
fn a_song_that_is_gone_keeps_its_place() {
    let (folder, mut home, ids) = filled("own gone", 4);
    let music = folder.join("music");
    let (id, _) = home.make_list("Set", &[ids[3], ids[1], ids[0], ids[1]]).unwrap();
    let order = songs(&home, id);
    // Another name and another folder: the same song.
    std::fs::create_dir(music.join("Moved")).unwrap();
    std::fs::rename(music.join("3.wav"), music.join("Moved/other name.wav")).unwrap();
    std::fs::rename(music.join("1.wav"), folder.join("1.wav")).unwrap();
    assert_eq!(home.look(&music).unwrap().gone, [ids[1]]);
    assert_eq!(songs(&home, id), order);
    let shown = home.lists().unwrap().into_iter().find(|list| list.name == "Set").unwrap();
    assert_eq!((shown.songs, shown.items.len()), (order.clone(), 4));
    let stick = home.library();
    let on_stick: Vec<_> = stick.playlists[0].songs.iter().map(|&song| stick.songs[song as usize].id).collect();
    assert_eq!(on_stick, [ids[3], ids[0]], "a stick only gets what is there, in the same order");
    std::fs::rename(folder.join("1.wav"), music.join("back.wav")).unwrap();
    home.look(&music).unwrap();
    assert_eq!(home.library().playlists[0].songs.len(), 4);
}

#[test]
fn everything_can_be_taken_back() {
    let (folder, mut home, ids) = filled("own undo", 4);
    let library = folder.join("library");
    let see = |home: &Home| (home.own_lists().unwrap(), home.library().playlists);
    let (mut seen, mut edits): (Vec<_>, Vec<Edit>) = (vec![see(&home)], Vec::new());
    let (a, edit) = home.make_list("A", &ids[..2]).unwrap();
    edits.push(edit);
    seen.push(see(&home));
    let (b, edit) = home.make_list("B", &ids).unwrap();
    edits.push(edit);
    type Step = Box<dyn Fn(&mut Home) -> Result<Edit, Problem>>;
    let steps: Vec<Step> = vec![
        Box::new(move |home| home.add_to_list(a, &[ids[2]], Some(1), false)),
        Box::new(move |home| home.move_in_list(b, &[4, 2], Some(1))),
        Box::new(move |home| home.place_list(b, Some(a))),
        Box::new(move |home| home.rename_list(a, "C")),
        Box::new(move |home| home.take_from_list(b, &[1])),
        Box::new(move |home| home.delete_list(a)),
        Box::new(move |home| home.bring_back(a)),
        Box::new(move |home| home.delete_list(b)),
    ];
    for step in steps {
        seen.push(see(&home));
        let edit = step(&mut home).unwrap();
        assert!(!edit.is_empty());
        edits.push(edit);
    }
    // And that can be taken back as well.
    let last = see(&home);
    let mut again = Vec::new();
    for (edit, before) in edits.iter().zip(&seen).rev() {
        again.push(home.take_back(edit).unwrap().unwrap());
        assert_eq!(see(&home), *before);
    }
    assert!(home.own_lists().unwrap().is_empty());
    for edit in again.iter().rev() {
        home.take_back(edit).unwrap().unwrap();
    }
    assert_eq!(see(&home), last);

    // When another window has changed the playlist since then, it stays.
    let edit = home.rename_list(a, "Mine").unwrap();
    Home::open(&library).unwrap().rename_list(a, "Theirs").unwrap();
    assert_eq!(home.take_back(&edit).unwrap(), None);
    assert_eq!(names(&home), ["Theirs"]);
}

#[test]
fn a_deleted_playlist_can_come_back() {
    let (folder, mut home, ids) = filled("own deleted", 2);
    let (a, _) = home.make_list("Set", &ids).unwrap();
    let (b, _) = home.make_list("Other", &[]).unwrap();
    home.delete_list(a).unwrap();
    assert_eq!(names(&home), ["Other"]);
    assert_eq!(home.deleted_lists().unwrap().iter().map(|list| list.id).collect::<Vec<_>>(), [a]);
    home.rename_list(a, "x").unwrap_err();
    home.add_to_list(a, &ids, None, true).unwrap_err();
    home.place_list(b, Some(a)).unwrap_err();
    assert!(folder.join("music/0.wav").is_file());
    let (c, _) = home.make_list("set", &[]).unwrap();
    home.bring_back(a).unwrap();
    assert_eq!(names(&home), ["Set (2)", "Other", "set"], "the old place, and a free name");
    assert_eq!((songs(&home, a), songs(&home, c)), (ids, vec![]));
    assert!(home.deleted_lists().unwrap().is_empty());
    // An empty one holds nothing that anybody could miss.
    home.delete_list(c).unwrap();
    assert!(home.deleted_lists().unwrap().is_empty());
}

/// Rule P4. One program looks through the folders and analyses with new versions, again and again. Another one sorts at
/// the same time. Each command must be there at once, and nothing else may happen to the playlists.
#[test]
fn the_analysis_never_touches_a_playlist() {
    let (folder, mut home, ids) = filled("own analysis", 12);
    let library = folder.join("library");
    let grid = What::Grid(Some(Grid { bpm: 99.0, first: 0.05, bar: true }));
    home.correct(ids[0], grid).unwrap();
    let (still, _) = home.make_list("Nobody touches this", &ids).unwrap();
    let (moving, _) = home.make_list("Sorted meanwhile", &ids).unwrap();
    let untouched = |rows: Vec<Vec<rusqlite::types::Value>>| {
        rows.into_iter().filter(|row| row[0] == rusqlite::types::Value::Blob(still.0.to_vec())).collect::<Vec<_>>()
    };
    let before = untouched(rows(&library));

    let (enough, rounds) = (AtomicBool::new(false), std::sync::atomic::AtomicU32::new(0));
    let (mut slowest, mut order) = (Duration::ZERO, numbers(&home, moving));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut other = Home::open(&library).unwrap();
            while !enough.load(Ordering::Relaxed) || rounds.load(Ordering::Relaxed) < 3 {
                let version = rounds.fetch_add(1, Ordering::Relaxed) + 1;
                other.look(&folder.join("music")).unwrap();
                let made = [Fake::beats(version, f64::from(version)), Fake::key(version, 3), Fake::wave(version)];
                let done = prepare(&mut other, &[&made[0], &made[1], &made[2]]).done.len();
                assert_eq!(done, 36, "the analysis really wrote something");
            }
        });
        for step in 0..60 {
            let (from, to) = (step * 7 % 12, step * 5 % 12);
            let (item, before) = (order[from], (from != to).then(|| order[to]));
            let begin = Instant::now();
            home.move_in_list(moving, &[item], before).unwrap();
            slowest = slowest.max(begin.elapsed());
            order.remove(from);
            let at = before.map_or(order.len(), |before| order.iter().position(|one| *one == before).unwrap());
            order.insert(at, item);
            assert_eq!(numbers(&home, moving), order);
        }
        enough.store(true, Ordering::Relaxed);
    });
    println!("{} rounds of analysis, slowest move {slowest:?}", rounds.into_inner());
    assert_eq!(untouched(rows(&library)), before, "not one byte");
    assert_eq!(numbers(&Home::open(&library).unwrap(), moving), order);
    let entry = home.entry(ids[0]).unwrap().unwrap();
    assert_eq!((entry.shown.grid.unwrap().bpm, entry.shown.grid_by_owner), (99.0, true));
    assert!(home.entry(ids[1]).unwrap().unwrap().shown.grid.unwrap().bpm < 50.0);
}

/// Makes this file one from before the playlists, as the last version of the program left it.
fn without_table(file: &Path) {
    let db = rusqlite::Connection::open(file).unwrap();
    db.execute_batch("DROP TABLE own_lists; VACUUM").unwrap();
}

#[test]
fn an_older_library_gets_playlists() {
    let (folder, mut home, ids) = filled("own older", 3);
    let library = folder.join("library");
    // Two backups from before, one of them of today.
    home.correct(ids[0], What::Grid(Some(Grid { first: 0.0, bpm: 99.0, bar: true }))).unwrap();
    drop(home);
    let file = library.join("library.sqlite");
    let [today] = &Home::backups(&library).unwrap()[..] else { panic!() };
    let old = today.with_file_name("library 2026-01-05.sqlite");
    without_table(&file);
    without_table(today);
    std::fs::copy(today, &old).unwrap();

    let mut home = Home::open(&library).unwrap();
    assert!(home.own_lists().unwrap().is_empty());
    let (id, _) = home.make_list("Set", &ids).unwrap();
    assert_eq!(home.entries().unwrap().len(), 3);
    drop(home);
    // Going back to a day before them keeps them.
    let restored = Home::restore(&library, &old).unwrap();
    assert_eq!((restored.lost, restored.lost_lists), (Some(0), Some(0)));
    assert_eq!(songs(&restored.home, id), ids);
}

/// The first page says where everything is, and a backup from before the playlists doesn't know where they are.
#[test]
fn playlists_are_found_without_the_first_page() {
    let (folder, mut home, ids) = filled("own first page", 3);
    let library = folder.join("library");
    home.correct(ids[0], What::Grid(Some(Grid { first: 0.0, bpm: 99.0, bar: true }))).unwrap();
    drop(home);
    let file = library.join("library.sqlite");
    let [today] = &Home::backups(&library).unwrap()[..] else { panic!() };
    let old = today.with_file_name("library 2026-01-05.sqlite");
    without_table(&file);
    without_table(today);
    std::fs::copy(today, &old).unwrap();
    let before = std::fs::read(today).unwrap();

    // Before the first change, the backup of today is made again.
    let mut home = Home::open(&library).unwrap();
    let (id, _) = home.make_list("Set", &ids).unwrap();
    home.correct(ids[1], What::Grid(Some(Grid { first: 0.0, bpm: 98.0, bar: true }))).unwrap();
    assert_ne!(std::fs::read(today).unwrap(), before);
    drop(home);
    let mut bytes = std::fs::read(&file).unwrap();
    bytes[..4096].fill(0);
    std::fs::write(&file, &bytes).unwrap();
    let restored = Home::restore(&library, &old).unwrap();
    assert_eq!((restored.lost, restored.lost_lists), (Some(0), Some(0)));
    assert_eq!(songs(&restored.home, id), ids);
    assert_eq!(restored.home.entry(ids[1]).unwrap().unwrap().shown.grid.unwrap().bpm, 98.0);
    drop(restored);

    // Only with older ones, nobody can say it.
    std::fs::remove_file(today).unwrap();
    std::fs::write(&file, &bytes).unwrap();
    let restored = Home::restore(&library, &old).unwrap();
    assert_eq!(restored.lost_lists, None);
    assert_eq!(restored.home.entries().unwrap().len(), 3);
}

/// Somebody went back to a day before the playlists, so the library has them somewhere else than the backup of today says.
#[test]
fn playlists_that_are_not_found_are_never_called_safe() {
    for more in [0, 40, 90] {
        let (folder, mut home, ids) = filled(&format!("own moved {more}"), 3);
        let library = folder.join("library");
        let grid = |bpm: u32| What::Grid(Some(Grid { first: 0.0, bpm: bpm.into(), bar: true }));
        home.correct(ids[0], grid(99)).unwrap();
        drop(home);
        let file = library.join("library.sqlite");
        let [today] = &Home::backups(&library).unwrap()[..] else { panic!() };
        let old = today.with_file_name("library 2026-01-05.sqlite");
        without_table(&file);
        without_table(today);
        std::fs::copy(today, &old).unwrap();
        // The backup of today knows the first place of the table.
        let mut home = Home::open(&library).unwrap();
        home.make_list("First", &ids).unwrap();
        for n in 0..more {
            home.correct(ids[n % 3], grid(100 + n as u32)).unwrap();
        }
        drop(home);
        let mut home = Home::restore(&library, &old).unwrap().home;
        let many: Vec<AudioId> = ids.iter().copied().cycle().take(30).collect();
        for n in 0..40 {
            home.make_list(&format!("Set {n}"), &many).unwrap();
        }
        let all = home.own_lists().unwrap();
        assert_eq!(all.len(), 41);
        drop(home);
        let mut bytes = std::fs::read(&file).unwrap();
        bytes[..4096].fill(0);
        std::fs::write(&file, &bytes).unwrap();
        let restored = Home::restore(&library, &old).unwrap();
        let found = restored.home.own_lists().unwrap();
        assert!(found.iter().all(|list| all.contains(list)), "{more}");
        assert!(restored.lost_lists.is_none() || found == all, "{more}: {} of 41", found.len());
    }
}

/// The backup of today can be the only one with what the owner said, also when it doesn't know the playlists.
#[test]
fn an_older_library_never_replaces_the_backup_of_today() {
    let (folder, mut home, ids) = filled("own put back", 2);
    let library = folder.join("library");
    let file = library.join("library.sqlite");
    let older = std::fs::read(&file).unwrap();
    home.correct(ids[0], What::Grid(Some(Grid { first: 0.0, bpm: 99.0, bar: true }))).unwrap();
    drop(home);
    let [today] = &Home::backups(&library).unwrap()[..] else { panic!() };
    std::fs::copy(&file, today).unwrap();
    without_table(today);
    let before = std::fs::read(today).unwrap();
    std::fs::write(&file, older).unwrap();
    let mut home = Home::open(&library).unwrap();
    home.make_list("Set", &ids).unwrap();
    assert_eq!(std::fs::read(today).unwrap(), before);
}

#[test]
fn going_back_to_a_backup_keeps_the_newer_playlists() {
    let (folder, mut home, ids) = filled("own backup", 4);
    let library = folder.join("library");
    let (a, _) = home.make_list("A", &ids[..2]).unwrap();
    let (b, _) = home.make_list("B", &ids[..1]).unwrap();
    let (c, _) = home.make_list("C", &ids[2..]).unwrap();
    // The backup of today was made before the first of them. So make another one now.
    let [old] = &Home::backups(&library).unwrap()[..] else { panic!() };
    std::fs::rename(old, old.with_file_name("library 2026-01-05.sqlite")).unwrap();
    let mut home = Home::open(&library).unwrap();
    home.backup_if_due().unwrap().unwrap();
    home.add_to_list(a, &ids[2..], None, false).unwrap();
    home.delete_list(b).unwrap();
    let (d, _) = home.make_list("D", &ids).unwrap();
    let last = home.own_lists().unwrap();
    drop(home);
    let backup = Home::backups(&library).unwrap().remove(0);
    let home = Home::restore(&library, &backup).unwrap().home;
    assert_eq!(home.own_lists().unwrap(), last);
    drop(home);

    // Now the row of A is damaged. The one of the backup stays, and the owner hears it.
    let db = rusqlite::Connection::open(library.join("library.sqlite")).unwrap();
    assert_eq!(db.execute("UPDATE own_lists SET name = 'X' WHERE id = ?", [a.0]).unwrap(), 1);
    drop(db);
    let home = Home::open(&library).unwrap();
    assert!(home.own_lists().unwrap_err().0.contains("damaged"));
    home.playlists().unwrap_err();
    drop(home);
    let restored = Home::restore(&library, &backup).unwrap();
    assert_eq!((restored.lost, restored.lost_lists), (Some(0), Some(1)));
    let home = restored.home;
    assert_eq!((songs(&home, a), songs(&home, c), songs(&home, d)), (ids[..2].to_vec(), ids[2..].to_vec(), ids));
    assert_eq!(names(&home), ["A", "C", "D"]);
}

/// A small one of the same thing: names, songs with their numbers, and what is deleted.
#[derive(Clone, Default, PartialEq, Debug)]
struct Model {
    lists: Vec<(ListId, Vec<(u32, AudioId)>)>,
    next: HashMap<ListId, u32>,
}

#[test]
fn random_commands_do_what_a_simple_model_does() {
    let (folder, home, ids) = filled("own random", 9);
    let library = folder.join("library");
    // Two windows with the same library.
    let mut homes = [home, Home::open(&library).unwrap()];
    let (mut model, mut undo): (Model, Vec<(Edit, Model)>) = Default::default();
    let mut dice = 0x2545_f491_4f6c_dd1d_u64;
    let mut below = |n: usize| {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        (dice >> 20) as usize % n
    };
    for step in 0..600 {
        let home = &mut homes[below(2)];
        let old = model.clone();
        let edit = if model.lists.is_empty() || below(12) == 0 && model.lists.len() < 6 {
            let songs: Vec<AudioId> = (0..below(5)).map(|_| ids[below(9)]).collect();
            let (id, edit) = home.make_list(&format!("List {step}"), &songs).unwrap();
            model.next.insert(id, 1 + songs.len() as u32);
            model.lists.push((id, (1..).zip(songs).collect()));
            edit
        } else {
            let which = below(model.lists.len());
            let (id, items) = model.lists[which].clone();
            let some: Vec<u32> = items.iter().filter(|_| below(3) == 0).map(|item| item.0).collect();
            let before = (!items.is_empty() && below(4) > 0).then(|| items[below(items.len())].0);
            let at = |items: &[(u32, AudioId)]| match before {
                Some(before) => items.iter().position(|item| item.0 == before).unwrap(),
                None => items.len(),
            };
            match below(10) {
                0..4 => {
                    let new: Vec<AudioId> = (0..1 + below(3)).map(|_| ids[below(9)]).collect();
                    let next = model.next.get_mut(&id).unwrap();
                    for (n, song) in new.iter().enumerate() {
                        let place = at(&items) + n;
                        model.lists[which].1.insert(place, (*next, *song));
                        *next += 1;
                    }
                    home.add_to_list(id, &new, before, true).unwrap()
                }
                4..7 => {
                    let (moved, stay): (Vec<_>, Vec<_>) =
                        items.iter().copied().partition(|item| some.contains(&item.0));
                    let staying = items[at(&items)..].iter().find(|item| !some.contains(&item.0));
                    let place = staying.map_or(stay.len(), |one| stay.iter().position(|item| item == one).unwrap());
                    model.lists[which].1 = [&stay[..place], &moved, &stay[place..]].concat();
                    home.move_in_list(id, &some, before).unwrap()
                }
                7 => {
                    model.lists[which].1.retain(|item| !some.contains(&item.0));
                    home.take_from_list(id, &some).unwrap()
                }
                8 => {
                    let list = model.lists.remove(which);
                    let place = below(model.lists.len() + 1);
                    let before = model.lists.get(place).map(|list| list.0);
                    model.lists.insert(place, list);
                    home.place_list(id, before).unwrap()
                }
                _ => {
                    model.lists.remove(which);
                    home.delete_list(id).unwrap()
                }
            }
        };
        assert_eq!(edit.is_empty(), model.lists == old.lists, "step {step}");
        if !edit.is_empty() {
            undo.push((edit, old));
        }
        // Sometimes a few steps back. The numbers that were used in between stay used.
        for _ in 0..if below(8) == 0 { below(5) } else { 0 } {
            let Some((edit, before)) = undo.pop() else { break };
            homes[below(2)].take_back(&edit).unwrap().unwrap();
            model.lists = before.lists;
        }
        let seen = homes[below(2)].own_lists().unwrap().into_iter();
        let seen = seen.map(|list| (list.id, list.items.iter().map(|item| (item.number, item.song)).collect()));
        assert_eq!(seen.collect::<Vec<_>>(), model.lists, "step {step}");
    }
}

/// The program that is killed. It moves one song after the other to the end, and says so after each one.
#[test]
#[ignore = "only started by the other test"]
fn the_program_that_sorts() {
    let Some(library) = std::env::var_os("SORT_LIBRARY") else { return };
    let mut home = Home::open(Path::new(&library)).unwrap();
    let id = home.own_lists().unwrap()[0].id;
    loop {
        let first = numbers(&home, id)[0];
        home.move_in_list(id, &[first], None).unwrap();
        println!("moved {first}");
    }
}

#[test]
fn a_kill_loses_at_most_the_command_in_progress() {
    let (folder, mut home, ids) = filled("own kill", 7);
    let library = folder.join("library");
    let (id, _) = home.make_list("Round and round", &ids).unwrap();
    drop(home);
    let (mut moves, mut turn) = (0, vec![1, 2, 3, 4, 5, 6, 7]);
    for round in 0..12 {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "playlists::the_program_that_sorts", "--ignored", "--nocapture"])
            .env("SORT_LIBRARY", &library)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(60 + 17 * round));
        child.kill().unwrap();
        let out = child.wait_with_output().unwrap();
        let said = String::from_utf8(out.stdout).unwrap().lines().filter(|line| line.contains("moved ")).count();
        let now = numbers(&Home::open(&library).unwrap(), id);
        turn.rotate_left(said % 7);
        if now != turn {
            // It was saved, and the program died before it could say so.
            turn.rotate_left(1);
        }
        assert_eq!(now, turn, "round {round}, after {said} moves");
        moves += said;
    }
    println!("{moves} moves in 12 rounds");
    assert!(moves > 20);
}
