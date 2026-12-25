//! Rules M6 to M8: files that were added alone, songs without a file, and what the owner takes out.

use crate::common::{Fake, Short, folder, prepare, put, wav};
use decks_home::{Home, Scan};
use decks_types::{AudioId, Key, What};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

fn alone(home: &mut Home, files: &[PathBuf]) -> Scan {
    home.scan_files(files, &AtomicBool::new(false), &mut |_, _| {}).unwrap()
}

fn shown(home: &Home) -> Vec<AudioId> {
    home.entries().unwrap().iter().map(|entry| entry.song.id).collect()
}

/// What the owner sees of the playlist that was made first.
fn songs_of(home: &Home) -> Vec<AudioId> {
    home.lists().unwrap().swap_remove(0).songs
}

fn new(name: &str) -> (PathBuf, Home) {
    let folder = folder(name);
    let home = Home::open(&folder.join("library")).unwrap();
    (folder, home)
}

#[test]
fn a_file_alone_brings_nothing_else_along() {
    let (folder, mut home) = new("alone");
    let one = put(&folder, "bought/one.wav", &wav(1));
    put(&folder, "bought/two.wav", &wav(2));
    let ids = alone(&mut home, std::slice::from_ref(&one)).new;
    assert_eq!((shown(&home), home.folders().unwrap(), home.single_files().unwrap()), (ids.clone(), vec![], vec![one]));
    assert_eq!((home.library().songs.len(), home.playlists().unwrap().len()), (1, 0));

    // Other folders come and go, and it stays.
    put(&folder, "music/three.wav", &wav(3));
    home.look(&folder.join("music")).unwrap();
    home.forget_folder(&folder.join("music")).unwrap();
    assert_eq!(home.library().songs.iter().map(|song| song.id).collect::<Vec<_>>(), ids);

    // The folder around it takes it over, and it leaves with that folder.
    let scan = home.look(&folder.join("bought")).unwrap();
    assert_eq!((scan.new.len(), scan.moved, home.single_files().unwrap()), (1, vec![], vec![]));
    alone(&mut home, &[folder.join("bought/two.wav")]);
    assert_eq!(home.single_files().unwrap(), Vec::<PathBuf>::new(), "its folder is there already");
    assert_eq!(home.leave(&folder.join("bought")).unwrap().len(), 2);
    assert_eq!(home.library().songs, []);
}

#[test]
fn a_file_that_cant_be_added_alone_says_why() {
    let (folder, mut home) = new("alone and wrong");
    let names = ["text.mp3", "cover.jpg", "set.m3u8", "old.ogg"];
    let mut files: Vec<PathBuf> = names.iter().map(|name| put(&folder, name, b"no music")).collect();
    files.push(folder.join("gone.wav"));
    files.push(folder.clone());
    let scan = alone(&mut home, &files);
    let why = |file: &Path| scan.unreadable.iter().find(|(path, _)| path == file).map(|(_, why)| why.as_str());
    let whys: Vec<&str> = files.iter().map(|file| why(file).unwrap()).collect();
    assert_eq!(scan.unreadable.len(), files.len());
    assert_eq!(
        whys[1..5].join(" "),
        "This isn't music. A playlist file needs its songs around it. Add the folder that \
        it is in. This is a kind of music file that we don't read: OGG. This file isn't there."
    );
    assert_eq!(whys[5], "This is no file.");
    assert_eq!((home.single_files().unwrap(), shown(&home)), (vec![], vec![]));
}

/// The last place is known as long as no other song has taken it.
#[test]
fn a_song_without_a_file_knows_where_it_was() {
    let (folder, mut home) = new("where");
    let music = folder.join("music");
    let files: Vec<PathBuf> = (0..3).map(|n| put(&folder, &format!("music/{n}.wav"), &wav(n))).collect();
    let ids = home.look(&music).unwrap().new;
    fs::remove_file(&files[0]).unwrap();
    fs::write(&files[1], wav(9)).unwrap();
    fs::rename(&files[2], folder.join("2 again.wav")).unwrap();
    let scan = home.look(&music).unwrap();
    assert_eq!(scan.gone, ids);
    let places = home.last_places().unwrap();
    let of = |n: usize| places.get(&ids[n]).cloned().unwrap_or_default();
    assert_eq!([of(0), of(1), of(2)], [vec![files[0].clone()], vec![], vec![files[2].clone()]]);

    // It is found again alone, with everything that is known of it.
    let scan = alone(&mut home, &[folder.join("2 again.wav")]);
    assert_eq!((scan.new, scan.moved, scan.gone), (vec![], vec![ids[2]], vec![ids[0], ids[1]]));
}

#[test]
fn a_song_that_is_taken_out_loses_nothing() {
    let (folder, mut home) = new("taken out");
    let music = folder.join("music");
    let files: Vec<PathBuf> = (0..3).map(|n| put(&folder, &format!("music/{n}.wav"), &wav(n))).collect();
    let ids = home.look(&music).unwrap().new;
    prepare(&mut home, &[&Fake::beats(1, 120.0)]);
    let mine = What::Key(Key::parse("Am"));
    home.correct(ids[1], mine).unwrap();
    home.make_list("Mine", &[ids[1], ids[0], ids[1]]).unwrap();
    assert_eq!(home.take_out(&ids).unwrap(), [], "their files are there");

    fs::remove_file(&files[1]).unwrap();
    // Also before a look has seen it.
    assert_eq!(home.take_out(&[ids[1], ids[2]]).unwrap(), [ids[1]]);
    assert_eq!(home.take_out(&[ids[1]]).unwrap(), [], "it is out already");
    assert_eq!((shown(&home), songs_of(&home)), (vec![ids[0], ids[2]], vec![ids[0]]));
    assert_eq!(home.look(&music).unwrap().gone, [], "nobody hears of it again");
    assert!(home.entry(ids[1]).unwrap().is_some());
    home.take_in(&[ids[1]]).unwrap();
    assert_eq!((shown(&home), songs_of(&home)), (ids.clone(), vec![ids[1], ids[0], ids[1]]));
    assert_eq!(home.last_places().unwrap()[&ids[1]], [files[1].clone()]);

    // Its places in the playlist keep their numbers, so a change that is made meanwhile counts for the right ones.
    home.take_out(&[ids[1]]).unwrap();
    let list = home.own_lists().unwrap().swap_remove(0);
    home.add_to_list(list.id, &[ids[2]], Some(list.items[1].number), false).unwrap();
    drop(home);
    let mut home = Home::open(&folder.join("library")).unwrap();
    assert_eq!(songs_of(&home), [ids[2], ids[0]]);

    put(&folder, "music/new name.wav", &wav(1));
    let scan = home.look(&music).unwrap();
    assert_eq!((scan.new, scan.moved), (vec![], vec![ids[1]]));
    assert_eq!((shown(&home), songs_of(&home)), (ids.clone(), vec![ids[1], ids[2], ids[0], ids[1]]));
    let beats = Fake::beats(1, 120.0);
    prepare(&mut home, &[&beats]);
    assert_eq!(beats.asked(), 0);
    let entry = home.entry(ids[1]).unwrap().unwrap();
    assert_eq!((entry.shown.key, entry.shown.key_by_owner), (Key::parse("Am"), true));
    // When it goes once more, the owner hears of it like of any other.
    fs::remove_file(folder.join("music/new name.wav")).unwrap();
    assert_eq!((home.look(&music).unwrap().gone, shown(&home)), (vec![ids[1]], ids));
}

#[test]
fn a_folder_that_leaves_takes_only_its_own_songs_along() {
    let (folder, mut home) = new("leave");
    for (name, number) in [("a/1.wav", 1), ("a/gone.wav", 2), ("a/in/3.wav", 3), ("b/4.wav", 4), ("b/also in a.wav", 1)]
    {
        put(&folder, name, &wav(number));
    }
    let (a, b) = (folder.join("a"), folder.join("b"));
    home.look(&a).unwrap();
    home.look(&a.join("in")).unwrap();
    home.look(&b).unwrap();
    let id = |home: &Home, name: &str| {
        let file = folder.join(name);
        home.entries().unwrap().iter().find(|entry| entry.files.contains(&file)).unwrap().song.id
    };
    let (both, gone, inner, other) =
        (id(&home, "a/1.wav"), id(&home, "a/gone.wav"), id(&home, "a/in/3.wav"), id(&home, "b/4.wav"));
    fs::remove_file(a.join("gone.wav")).unwrap();
    home.look(&a).unwrap();
    home.make_list("Mine", &[both, gone, inner, other]).unwrap();
    // Its disk isn't there any more.
    fs::rename(&a, folder.join("away")).unwrap();
    let mut left = home.leave(&a).unwrap();
    left.sort();
    let mut want = vec![gone, inner];
    want.sort();
    assert_eq!((left, home.folders().unwrap()), (want, vec![b.clone()]));
    assert_eq!((shown(&home).len(), songs_of(&home)), (2, vec![both, other]));
    assert!(home.leave(&a).is_err(), "it isn't in the library any more");
    fs::rename(folder.join("away"), &a).unwrap();
    assert_eq!(home.look(&a).unwrap().new, []);
    assert_eq!(songs_of(&home), [both, inner, other]);
    // One inside another one that was added is still there with that one.
    home.look(&a.join("in")).unwrap();
    assert_eq!((home.leave(&a.join("in")).unwrap(), home.library().songs.len()), (vec![], 3));
}

/// A stop keeps what was read, and doesn't call the rest gone.
#[test]
fn a_stop_among_single_files_loses_nothing() {
    let (folder, mut home) = new("alone and stopped");
    let files: Vec<PathBuf> = (0..6).map(|n| put(&folder, &format!("{n}.wav"), &wav(n))).collect();
    alone(&mut home, &files);
    let stop = AtomicBool::new(false);
    let scan = home.scan_files(&files, &stop, &mut |done, _| stop.store(done == 2, Ordering::Relaxed)).unwrap();
    assert!(scan.stopped);
    assert_eq!((scan.gone, home.library().songs.len()), (vec![], 6));
}

/// Going back to a backup doesn't forget them (rule M3).
#[test]
fn files_that_were_added_alone_survive_going_back() {
    let (folder, mut home) = new("alone and back");
    let library = folder.join("library");
    put(&folder, "music/0.wav", &wav(0));
    home.look(&folder.join("music")).unwrap();
    // Its first change makes the backup of today.
    home.wrote(1, 1).unwrap();
    let one = put(&folder, "one.wav", &wav(1));
    alone(&mut home, std::slice::from_ref(&one));
    drop(home);
    let backup = Home::backups(&library).unwrap().swap_remove(0);
    let home = Home::restore(&library, &backup).unwrap().home;
    assert_eq!(home.single_files().unwrap(), [one]);
}
