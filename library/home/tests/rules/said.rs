//! Rules C5 to C9, and N3.

use crate::common::{Short, folder, put, wav};
use decks_analyse::DECODER;
use decks_home::Home;
use decks_types::{AudioId, Correction, Device, Field, Grid, Key, Library, MOST_REPLACED, Stamp, What};
use std::path::PathBuf;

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

fn by(device: u32, count: u64, id: AudioId, what: What, replaces: &[Stamp]) -> Correction {
    Correction { id, what, stamp: Stamp { count, by: Device(device) }, replaces: replaces.to_vec(), decoder: DECODER }
}

/// Rule C5. The count comes from the file and not from the corrections, and `take` raises it.
#[test]
fn no_count_is_used_twice() {
    let (folder, mut home, ids) = filled("counts", 2);
    assert_ne!(home.device(), Device(0));
    let mut seen = vec![home.correct(ids[0], grid(120.0)).unwrap().stamp];
    home.take(&[by(7, 40, ids[1], grid(99.0), &[])]).unwrap();
    seen.push(home.correct(ids[0], grid(121.0)).unwrap().stamp);
    // Two windows with the same file.
    let mut other = Home::open(&folder.join("library")).unwrap();
    assert_eq!(other.device(), home.device());
    for _ in 0..5 {
        seen.push(other.correct(ids[0], grid(122.0)).unwrap().stamp);
        seen.push(home.correct(ids[1], What::Key(None)).unwrap().stamp);
    }
    assert_eq!(seen.iter().map(|stamp| stamp.count).collect::<Vec<_>>(), [vec![1], (41..=51).collect()].concat());
    // Another library is another device.
    assert_ne!(Home::open(&folder.join("second")).unwrap().device(), home.device());
}

/// Rule C5: no stick can use up all numbers.
#[test]
fn a_count_near_the_end_locks_nobody_out() {
    let (_, mut home, ids) = filled("hostile", 1);
    let id = ids[0];
    let evil = [u64::MAX, u64::MAX - 1, i64::MAX as u64, i64::MAX as u64 + 1, (1 << 62) + 1]
        .map(|count| by(9, count, id, grid(66.0), &[]));
    assert_eq!(home.take(&evil).unwrap(), []);
    assert_eq!(home.correct(id, grid(120.0)).unwrap().stamp.count, 1);
    // The largest one that is taken. The owner goes on above it, and has the last word.
    let edge = by(9, 1 << 62, id, grid(66.0), &[]);
    let taken = home.take(&[evil[0].clone(), edge.clone(), evil[1].clone()]).unwrap();
    assert_eq!(taken, std::slice::from_ref(&edge));
    assert_eq!(home.library().shown(&[])[0].grid.unwrap().bpm, 66.0);
    let mine = home.correct(id, grid(121.0)).unwrap();
    assert_eq!((mine.stamp.count, home.library().shown(&[])[0].grid.unwrap().bpm), ((1 << 62) + 1, 121.0));
    // A player that saw it goes on from there, and the Mac hears it.
    let player = by(5, mine.stamp.count + 1, id, grid(122.0), &[mine.stamp]);
    assert_eq!(home.take(std::slice::from_ref(&player)).unwrap(), std::slice::from_ref(&player));
    // So does another Mac, also when the stick has them in another order.
    let (_, mut second, _) = filled("hostile-2", 1);
    assert_eq!(second.take(&[player.clone(), mine, edge]).unwrap().len(), 3);
    assert_eq!(second.correct(id, grid(123.0)).unwrap().stamp.count, player.stamp.count + 1);
}

/// Rule C5: this library is an older copy, because somebody else has our number and went further.
#[test]
fn our_own_number_from_somewhere_else_makes_a_new_one() {
    let (folder, mut home, ids) = filled("twin", 1);
    let mine = home.correct(ids[0], grid(120.0)).unwrap();
    assert_eq!(home.take(std::slice::from_ref(&mine)).unwrap(), []);
    let device = home.device();
    assert_eq!(device, mine.stamp.by);
    let twin = by(device.0, 2, ids[0], grid(130.0), &[mine.stamp]);
    assert_eq!(home.take(std::slice::from_ref(&twin)).unwrap(), std::slice::from_ref(&twin));
    assert_ne!(home.device(), device);
    let next = home.correct(ids[0], grid(140.0)).unwrap();
    assert_eq!((next.stamp.count, next.stamp.by, next.replaces), (3, home.device(), vec![twin.stamp]));
    assert_eq!(Home::open(&folder.join("library")).unwrap().device(), home.device());
}

/// Rules C6 and C7.
#[test]
fn the_owner_ends_a_disagreement() {
    let (_, mut home, ids) = filled("heads", 2);
    let first = home.correct(ids[0], grid(120.0)).unwrap();
    assert_eq!(first.replaces, []);
    let theirs = by(7, 1, ids[0], grid(60.0), &[]);
    let same = [by(7, 5, ids[1], What::Key(None), &[]), by(8, 5, ids[1], What::Key(None), &[])];
    home.take(&[theirs.clone(), same[0].clone(), same[1].clone()]).unwrap();
    let all = home.disagreements().unwrap();
    assert_eq!(all.len(), 1, "the same word twice is none");
    assert_eq!((all[0].id, all[0].title.as_str(), all[0].heads.all().len()), (ids[0], "0", 2));
    assert!(home.entries().unwrap()[0].shown.grid_disagrees);
    // A stick gets both, so that a player sees it too.
    assert_eq!(home.library().corrections.len(), 4);
    let choice = home.correct(ids[0], grid(60.0)).unwrap();
    let mut both = vec![first.stamp, theirs.stamp];
    both.sort();
    assert_eq!(choice.replaces, both);
    assert_eq!(home.disagreements().unwrap(), []);
    assert_eq!(home.history(ids[0], Field::Grid).unwrap().len(), 3);
    // One about a song that we never saw is still told.
    let unknown = AudioId([3; 16]);
    home.take(&[by(7, 9, unknown, grid(60.0), &[]), by(8, 9, unknown, grid(61.0), &[])]).unwrap();
    assert_eq!(home.disagreements().unwrap()[0].id, unknown);
}

/// Rule C9.
#[test]
fn impossible_corrections_are_left_out() {
    let (_, mut home, ids) = filled("impossible", 1);
    let with = |bpm, first| What::Grid(Some(Grid { bpm, first, bar: false }));
    let bad = [with(f64::NAN, 0.0), with(0.9, 0.0), with(1000.1, 0.0), with(120.0, -0.1), with(120.0, f64::INFINITY)];
    let bad = [&bad[..], &[What::Key(Some(Key { tonic: 12, minor: false }))]].concat();
    for what in &bad {
        assert!(home.correct(ids[0], *what).is_err());
        assert_eq!(home.take(&[by(7, 5, ids[0], *what, &[])]).unwrap(), []);
    }
    let old: Vec<Stamp> = (1..=MOST_REPLACED as u64 + 1).map(|count| Stamp { count, by: Device(3) }).collect();
    let many = by(7, 100, ids[0], grid(120.0), &old);
    let most = by(7, 101, ids[0], grid(120.0), &old[1..]);
    assert_eq!(home.take(&[many, most.clone()]).unwrap(), std::slice::from_ref(&most));
    assert_eq!(home.history(ids[0], Field::Grid).unwrap(), [most], "with all that it replaces");
}

/// Rule N3.
#[test]
fn a_stick_keeps_what_its_older_library_didnt_have() {
    let (_, mut home, ids) = filled("taken", 2);
    let id = ids[0];
    let a = by(7, 1, id, grid(100.0), &[]);
    let b = by(7, 2, id, grid(101.0), &[a.stamp]);
    let c = by(8, 3, id, grid(102.0), &[b.stamp]);
    let key = by(7, 4, id, What::Key(None), &[]);
    let other = by(7, 5, ids[1], grid(103.0), &[]);
    let all = [&a, &b, &c, &key, &other].map(Clone::clone);
    let library = |corrections: &[&Correction]| Library {
        corrections: corrections.iter().map(|one| (*one).clone()).collect(),
        ..Library::default()
    };
    // The library had them, but we don't: they stay.
    assert_eq!(home.taken(&library(&[&a, &b, &c, &key]), &all).unwrap(), []);
    home.take(&all).unwrap();
    assert_eq!(home.taken(&library(&[]), &all).unwrap(), []);
    assert_eq!(home.taken(&library(&[&a]), &all).unwrap(), std::slice::from_ref(&a), "b came later");
    // Only c itself, although it replaces the others: without them in the library, a player couldn't know that.
    assert_eq!(home.taken(&library(&[&c]), &all).unwrap(), std::slice::from_ref(&c));
    assert_eq!(home.taken(&home.pack(None).unwrap().library, &all).unwrap(), all);
    // A choice of the owner here replaces everything here. That is no reason to take c off a stick without it.
    let mine = home.correct(id, grid(110.0)).unwrap();
    assert_eq!(home.taken(&library(&[&mine]), &all).unwrap(), []);
    // The same stamp for another word is damage. It isn't the one that we have.
    let false_a = by(7, 1, id, grid(66.0), &[]);
    assert_eq!(home.taken(&library(&[&a, &false_a]), &[false_a]).unwrap(), []);
}

/// Rule C5: somebody copies an older library over the present one. Then the same count would be used twice, also by a
/// program that has the library open all the time.
#[test]
fn an_older_library_in_the_same_place_takes_a_new_number() {
    for open in [true, false] {
        let (folder, mut home, ids) = filled(&format!("older in place {open}"), 2);
        let library = folder.join("library");
        let first = home.correct(ids[0], grid(120.0)).unwrap();
        let file = library.join("library.sqlite");
        let old = std::fs::read(&file).unwrap();
        let second = home.correct(ids[0], grid(121.0)).unwrap();
        assert_eq!(second.stamp, Stamp { count: 2, by: first.stamp.by });
        // This keeps the place on the disk.
        std::fs::write(&file, old).unwrap();
        if !open {
            home = Home::open(&library).unwrap();
        }
        let other = home.correct(ids[0], grid(122.0)).unwrap();
        assert_ne!(other.stamp.by, first.stamp.by);
        assert_eq!((other.stamp.count, other.replaces), (3, vec![first.stamp]));
        assert_eq!(home.device(), other.stamp.by);
        assert!(home.made_here(second.stamp), "it was said on this Mac");
        // The one that the older library doesn't know comes back from a stick, and the owner sees both.
        assert_eq!(home.take(&[first, second.clone()]).unwrap(), [second]);
        assert_eq!(home.disagreements().unwrap().len(), 1);
        // From here on, nothing is new any more.
        assert_eq!(home.correct(ids[1], grid(99.0)).unwrap().stamp, Stamp { count: 4, by: other.stamp.by });
        assert_eq!(Home::open(&library).unwrap().device(), other.stamp.by);
    }
}

/// Rule C5: a copy of the library, for example on a second Mac, never uses the number of the first one.
#[test]
fn a_copy_of_the_library_takes_its_own_number() {
    let (folder, mut home, ids) = filled("copied", 1);
    let old = home.correct(ids[0], grid(120.0)).unwrap();
    let first = home.device();
    drop(home);
    std::fs::create_dir(folder.join("second")).unwrap();
    for name in ["library.sqlite", "waves.sqlite"] {
        std::fs::copy(folder.join("library").join(name), folder.join("second").join(name)).unwrap();
    }
    let (mut home, mut copy) =
        (Home::open(&folder.join("library")).unwrap(), Home::open(&folder.join("second")).unwrap());
    assert_eq!(home.device(), first, "the first one keeps its number");
    assert_ne!(copy.device(), first);
    let second = copy.device();
    drop(copy);
    copy = Home::open(&folder.join("second")).unwrap();
    assert_eq!(copy.device(), second, "and the copy changes it only once");

    // The same count, on both.
    let (one, two) = (home.correct(ids[0], grid(121.0)).unwrap(), copy.correct(ids[0], grid(122.0)).unwrap());
    assert_eq!((one.stamp.count, two.stamp.count), (2, 2));
    assert!(copy.made_here(old.stamp) && copy.made_here(two.stamp) && !copy.made_here(one.stamp));
    assert!(home.made_here(old.stamp) && home.made_here(one.stamp) && !home.made_here(two.stamp));
    home.take(std::slice::from_ref(&two)).unwrap();
    copy.take(std::slice::from_ref(&one)).unwrap();
    for home in [&home, &copy] {
        let said = home.said(ids[0], Field::Grid).unwrap().unwrap();
        assert_eq!((said.all().len(), said.disagree()), (2, true), "nobody loses a word in silence");
    }
}

/// Rule C8: beats that nobody heard again keep the number of their decoder, and so the warning.
#[test]
fn a_copied_grid_keeps_its_decoder() {
    let (_folder, mut home, ids) = filled("other decoder", 1);
    home.correct_as(ids[0], grid(120.0), 77).unwrap();
    assert!(home.entries().unwrap()[0].shown.grid_other_decoder);
    assert_eq!(home.said(ids[0], Field::Grid).unwrap().unwrap().first().decoder, 77);
    home.correct(ids[0], grid(120.0)).unwrap();
    assert!(!home.entries().unwrap()[0].shown.grid_other_decoder);
}

/// Rule C9.
#[test]
fn no_beat_is_after_the_end() {
    let (_folder, mut home, ids) = filled("late beat", 1);
    let at = |first| What::Grid(Some(Grid { bpm: 120.0, first, bar: true }));
    for first in [0.11, 1e6, 1e300] {
        assert!(home.correct(ids[0], at(first)).is_err(), "{first}");
    }
    home.correct(ids[0], at(0.09)).unwrap();
    // Nobody knows how long this song is. A number without any beats is still refused.
    let unknown = AudioId([7; 16]);
    home.correct(unknown, at(5.0)).unwrap();
    assert!(home.correct(unknown, at(1e300)).is_err());
}
