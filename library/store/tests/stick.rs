//! Rules S1 to S9 and N1 of `../../SPEC.md`, as far as files alone can show them. Power cuts on real disk images are in
//! `../../torture`. With `LIBRARY_STICK=/some/folder`, all of it runs there, for example on a FAT32 disk.

use decks_store::{Problem, Read, Ready, corrections, made_up, read};
use decks_types::{AudioId, Correction, Device, Grid, Key, Library, Stamp, What};
use std::fs;
use std::path::{Path, PathBuf};

/// A folder that plays the stick. It is gone at the end.
struct Stick(PathBuf);

impl Stick {
    fn new(name: &str) -> Stick {
        let top = std::env::var_os("LIBRARY_STICK").unwrap_or(env!("CARGO_TARGET_TMPDIR").into());
        let folder = Path::new(&top).join(format!("stick {name} #1"));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Stick(folder)
    }

    /// All files with their content.
    fn files(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let Ok(folder) = fs::read_dir(self.0.join("DECKS")) else { return Vec::new() };
        let mut files: Vec<PathBuf> = folder.map(|file| file.unwrap().path()).collect();
        files.sort();
        files.into_iter().map(|path| (path.clone(), fs::read(path).unwrap())).collect()
    }
}

impl Drop for Stick {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Each write as after a new repair, so that an error in one of them doesn't stop the next.
fn ready(top: &Path) -> Result<Ready, Problem> {
    Ready::test_folder(top).map_err(|problem| Problem::Stick(problem.0))
}

fn publish(top: &Path, library: &Library) -> Result<(), Problem> {
    decks_store::publish(&ready(top)?, library)
}

fn add(top: &Path, correction: &Correction) -> Result<(), Problem> {
    corrections::add(&ready(top)?, correction)
}

fn clear(top: &Path, device: Device, known: &[Correction]) -> Result<(), Problem> {
    corrections::clear(&ready(top)?, device, known)
}

fn versions(count: usize) -> Vec<Library> {
    let mut all = vec![made_up::library(1, 25)];
    while all.len() < count {
        all.push(made_up::next_day(&all[all.len() - 1], 1));
    }
    all
}

#[test]
fn it_gives_back_what_was_published() {
    let stick = Stick::new("round");
    assert_eq!(read(&stick.0), Err(Problem::Nothing));
    // Growing, shrinking, empty, in another order, and with a smaller number than before.
    let mut list = versions(6);
    list.push(made_up::library(2, 0));
    list.push(made_up::library(3, 400));
    let mut turned = list[7].clone();
    turned.songs.reverse();
    turned.corrections.reverse();
    turned.playlists.reverse();
    turned.playlists[0].songs.push(u32::MAX);
    let twice = turned.songs[5].clone();
    turned.songs.insert(20, twice);
    turned.number = u64::MAX;
    list.push(turned);
    list.push(made_up::library(1, 25));
    for library in list {
        publish(&stick.0, &library).unwrap();
        assert_eq!(read(&stick.0), Ok(Read { library, older: false }));
    }
    let names: Vec<_> = fs::read_dir(&stick.0).unwrap().map(|file| file.unwrap().file_name()).collect();
    assert_eq!(names, ["DECKS"]);
}

/// Rule S8.
#[test]
fn damage_gives_an_older_library_or_says_so() {
    let stick = Stick::new("damage");
    let list = versions(5);
    for (i, library) in list.iter().enumerate() {
        publish(&stick.0, library).unwrap();
        let before = i.checked_sub(1).map(|i| &list[i]);
        let files = stick.files();
        for (path, content) in &files {
            let step = 1 + content.len() / 60;
            let cuts = (0..content.len()).step_by(step).map(|end| content[..end].to_vec());
            let flips = (0..content.len()).step_by(step).chain(0..content.len().min(70)).map(|at| {
                let mut wrong = content.clone();
                wrong[at] ^= 1 << (at % 8);
                wrong
            });
            let mut longer = content.clone();
            longer.push(0);
            for wrong in cuts.chain(flips).chain([longer]).map(Some).chain([None]) {
                match wrong {
                    Some(wrong) => fs::write(path, wrong).unwrap(),
                    None => fs::remove_file(path).unwrap(),
                }
                let now = read(&stick.0);
                let ok = match &now {
                    Ok(read) if read.older => Some(&read.library) == before,
                    Ok(read) => read.library == *library,
                    Err(problem) => i == 0 && matches!(problem, Problem::Damaged(_)),
                };
                assert!(ok, "version {i}, {}", path.display());
            }
            fs::write(path, content).unwrap();
        }
        assert_eq!(read(&stick.0), Ok(Read { library: library.clone(), older: false }));
    }

    // Everything damaged, in two ways.
    for (path, content) in stick.files() {
        fs::write(path, &content[..content.len() / 2]).unwrap();
    }
    assert!(matches!(read(&stick.0), Err(Problem::Damaged(_))));
    for (path, _) in stick.files() {
        fs::write(path, []).unwrap();
    }
    assert!(matches!(read(&stick.0), Err(Problem::Damaged(_))));
    // It can be used again.
    publish(&stick.0, &list[0]).unwrap();
    assert_eq!(read(&stick.0), Ok(Read { library: list[0].clone(), older: false }));
}

/// Only some moments, because each `publish` waits for the disk. `../../torture` tries all of them.
#[test]
fn an_unfinished_publish_changes_nothing() {
    let stick = Stick::new("unfinished");
    let list = versions(5);
    for (i, library) in list.iter().enumerate() {
        let before = stick.files();
        publish(&stick.0, library).unwrap();
        let after = stick.files();
        // The large file that is new or different, with only a part of the new content, and the old note.
        let old = |path: &Path| before.iter().find(|(old, _)| old == path).map(|(_, content)| content.clone());
        let changed: Vec<_> = after.iter().filter(|(path, new)| old(path).as_ref() != Some(new)).collect();
        let (path, new) = changed.iter().max_by_key(|(_, new)| new.len()).unwrap();
        for end in (0..new.len()).step_by(1 + new.len() / 12) {
            for (path, _) in stick.files() {
                match old(&path) {
                    Some(old) => fs::write(path, old).unwrap(),
                    // The first thing on a new stick is the note, and it says "nothing yet". It isn't in `before`.
                    None if i == 0 && path.extension().is_some_and(|ending| ending == "NR") => {}
                    None => fs::remove_file(path).unwrap(),
                }
            }
            let mut half = old(path).unwrap_or_default();
            let rest = half.split_off(end.min(half.len()));
            half = new[..end].to_vec();
            half.extend(rest);
            fs::write(path, half).unwrap();
            match read(&stick.0) {
                Ok(read) => assert_eq!(read.library, list[i.checked_sub(1).unwrap()]),
                Err(problem) => assert!(i == 0 && !matches!(problem, Problem::Stick(_)), "{problem:?}"),
            }
            // The next one works, and the damaged one is written over.
            publish(&stick.0, library).unwrap();
            assert_eq!(read(&stick.0), Ok(Read { library: library.clone(), older: false }));
        }
    }
    assert_eq!(stick.files().len(), 4);
}

#[test]
#[cfg(unix)]
fn a_stick_that_cant_be_written_to() {
    use std::os::unix::fs::PermissionsExt;
    let lock = |stick: &Stick, on: bool| {
        let folder = stick.0.join("DECKS");
        for (path, _) in stick.files() {
            fs::set_permissions(path, PermissionsExt::from_mode(if on { 0o400 } else { 0o600 })).unwrap();
        }
        fs::set_permissions(folder, PermissionsExt::from_mode(if on { 0o500 } else { 0o700 })).unwrap();
    };
    let stick = Stick::new("closed");
    let list = versions(3);
    publish(&stick.0, &list[0]).unwrap();
    publish(&stick.0, &list[1]).unwrap();
    let before = stick.files();
    lock(&stick, true);
    // The root user may write everywhere, and FAT32 has no such rights. Then there is nothing to see.
    if fs::write(stick.0.join("DECKS/TRY"), "").is_ok() {
        return;
    }
    assert_eq!(read(&stick.0).unwrap().library, list[1]);
    assert_eq!(corrections::read(&stick.0).unwrap().all, []);
    assert!(matches!(publish(&stick.0, &list[2]), Err(Problem::Stick(_))));
    assert!(matches!(add(&stick.0, &said(1, 1)), Err(Problem::Stick(_))));
    lock(&stick, false);
    assert_eq!(stick.files(), before);
    assert_eq!(read(&stick.0), Ok(Read { library: list[1].clone(), older: false }));
}

/// A disk can refuse to read a file for a moment. That file can be the newest good one. A folder with its name plays this:
/// it can be opened, but not read.
#[test]
fn nothing_is_written_when_a_file_cant_be_read() {
    let stick = Stick::new("unread");
    let list = versions(4);
    list[..3].iter().for_each(|library| publish(&stick.0, library).unwrap());
    add(&stick.0, &said(1, 7)).unwrap();
    let before = stick.files();
    let away = |path: &Path| PathBuf::from(format!("{}~", path.display()));
    let (notes, libraries): (Vec<_>, Vec<_>) =
        before.iter().map(|(path, _)| path).partition(|path| path.to_string_lossy().contains("00000007"));
    assert_eq!((notes.len(), libraries.len()), (3, 4));
    for names in [notes, libraries] {
        for mask in 1..1_usize << names.len() {
            let hurt: Vec<&PathBuf> = (0..names.len()).filter(|i| mask >> i & 1 == 1).map(|i| names[i]).collect();
            for path in &hurt {
                fs::rename(path, away(path)).unwrap();
                fs::create_dir(path).unwrap();
            }
            let done = if names.len() == 3 {
                [add(&stick.0, &said(2, 7)), clear(&stick.0, Device(7), &[said(1, 7)])]
            } else {
                [publish(&stick.0, &list[3]), Err(Problem::Nothing)]
            };
            for path in &hurt {
                fs::remove_dir(path).unwrap();
                fs::rename(away(path), path).unwrap();
            }
            assert!(done.iter().all(|done| done.is_err()), "{hurt:?}: {done:?}");
            assert!(stick.files() == before, "{hurt:?}: something was written");
        }
    }
    assert_eq!(read(&stick.0), Ok(Read { library: list[2].clone(), older: false }));
}

#[test]
fn a_stick_that_isnt_there() {
    let gone = Path::new(env!("CARGO_TARGET_TMPDIR")).join("no stick");
    assert!(matches!(read(&gone), Err(Problem::Stick(_))));
    assert!(matches!(publish(&gone, &versions(1)[0]), Err(Problem::Stick(_))));
    assert!(matches!(corrections::read(&gone), Err(Problem::Stick(_))));
    assert!(matches!(add(&gone, &said(1, 1)), Err(Problem::Stick(_))));
    assert!(!gone.exists());
}

fn said(count: u64, by: u32) -> Correction {
    let what = match count % 4 {
        0 => What::Grid(Some(Grid { bpm: 100.0 + count as f64, first: 0.25, bar: count.is_multiple_of(8) })),
        1 => What::Key(Some(Key::new(count as u8, true))),
        2 => What::Grid(None),
        _ => What::Found(decks_types::Field::Key),
    };
    let stamp = Stamp { count, by: Device(by) };
    // Some are longer than 255 bytes would allow with their checksum, and some replace nothing.
    let replaces = (1..=count % 17).map(|i| Stamp { count: i, by: Device(i as u32) }).collect();
    Correction { id: AudioId([count as u8; 16]), what, stamp, replaces, decoder: count as u32 }
}

fn sorted(mut all: Vec<Correction>) -> Vec<Correction> {
    all.sort_by_key(|correction| (correction.stamp.by, correction.stamp.count));
    all
}

#[test]
fn corrections_come_and_go() {
    let stick = Stick::new("corrections");
    assert_eq!(corrections::read(&stick.0), Ok(corrections::Corrections::default()));
    let mut all = Vec::new();
    for count in 1..=40 {
        let new = said(count, [1, 2, u32::MAX][count as usize % 3]);
        add(&stick.0, &new).unwrap();
        // Once more changes nothing.
        add(&stick.0, &new).unwrap();
        all.push(new);
        let now = corrections::read(&stick.0).unwrap();
        assert_eq!((sorted(now.all), now.damaged), (sorted(all.clone()), 0));
    }
    // The files of other programs don't disturb.
    fs::write(stick.0.join("DECKS/._00000001.C1"), "x").unwrap();
    fs::write(stick.0.join("DECKS/0000001.C1"), "x").unwrap();
    // The Mac knows the first 20.
    for device in [1, 2, 3, u32::MAX] {
        clear(&stick.0, Device(device), &all[..20]).unwrap();
    }
    assert_eq!(sorted(corrections::read(&stick.0).unwrap().all), sorted(all[20..].to_vec()));
    for device in [1, 2, u32::MAX] {
        clear(&stick.0, Device(device), &all).unwrap();
    }
    assert_eq!(corrections::read(&stick.0).unwrap().all, []);
}

#[test]
fn one_damaged_file_loses_no_correction() {
    let stick = Stick::new("one damaged");
    for count in 1..=3 {
        let before = stick.files();
        add(&stick.0, &said(count, 7)).unwrap();
        let wanted: Vec<_> = (1..=count).map(|count| said(count, 7)).collect();
        let files = stick.files();
        assert_eq!(files.len(), 3);
        for (path, content) in &files {
            let wrong = (0..content.len()).flat_map(|at| {
                let mut flipped = content.clone();
                flipped[at] ^= 0x10;
                [flipped, content[..at].to_vec()]
            });
            for wrong in wrong.map(Some).chain([None]) {
                match wrong {
                    Some(wrong) => fs::write(path, wrong).unwrap(),
                    None => fs::remove_file(path).unwrap(),
                }
                let now = corrections::read(&stick.0).unwrap();
                assert_eq!((sorted(now.all), now.damaged), (wanted.clone(), 0));
            }
            fs::write(path, content).unwrap();
        }
        // A power cut after a part of the first of the two files: the corrections from before are all there.
        for (path, new) in &files {
            let Some((_, old)) = before.iter().find(|(old, _)| old == path) else { continue };
            for end in 0..new.len() {
                before.iter().for_each(|(path, old)| fs::write(path, old).unwrap());
                let mut half = new[..end].to_vec();
                half.extend(old.get(end..).unwrap_or_default());
                fs::write(path, half).unwrap();
                let now = corrections::read(&stick.0).unwrap();
                assert_eq!(now.damaged, 0);
                let now = sorted(now.all);
                assert!(now == wanted || now == wanted[..count as usize - 1], "{} {end}", path.display());
            }
        }
        files.iter().for_each(|(path, content)| fs::write(path, content).unwrap());
    }
}

#[test]
fn what_is_lost_is_counted() {
    let stick = Stick::new("lost");
    let all: Vec<_> = (1..=10).map(|count| said(count, 7)).collect();
    all.iter().for_each(|correction| add(&stick.0, correction).unwrap());
    // The same damage in all files: they all begin with the same corrections.
    for (path, mut content) in stick.files() {
        content[200] ^= 1;
        fs::write(path, content).unwrap();
    }
    let now = corrections::read(&stick.0).unwrap();
    assert_eq!((now.all.len(), now.damaged), (9, 1));
    assert!(now.all.iter().all(|correction| all.contains(correction)));
    // It isn't forgotten when the player goes on, and only when the Mac has seen it.
    add(&stick.0, &said(11, 7)).unwrap();
    let later = corrections::read(&stick.0).unwrap();
    assert_eq!((later.all.len(), later.damaged), (now.all.len() + 1, now.damaged));
    clear(&stick.0, Device(7), &all).unwrap();
    assert_eq!(
        corrections::read(&stick.0).unwrap(),
        corrections::Corrections { all: vec![said(11, 7)], damaged: 0, devices: vec![said(11, 7).stamp.by] }
    );
}
