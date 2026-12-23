//! Rules 24, 31 and 32: what players write.

use crate::common::{Files, Folder, Rng, files, put, seeds, what};
use library_store::corrections::{Corrections, add, clear, read};
use library_store::{Problem, shelves};
use library_types::{Correction, Device, Field, Grid, What, settle};
use std::path::{Path, PathBuf};

const DEVICES: [u32; 7] = [0, 1, 2, 10, 11, 4_000_000_000, u32::MAX];

/// Corrections of these devices, each one with a count of its own.
fn some(rng: &mut Rng, many: usize, devices: &[u32]) -> Vec<Correction> {
    let ids: Vec<_> = (0..4).map(|_| rng.id()).collect();
    let mut count = 0;
    let one = |_| {
        count += rng.below(3) as u64 + 1;
        Correction { id: *rng.pick(&ids), what: what(rng), count, by: Device(*rng.pick(devices)) }
    };
    (0..many).map(one).collect()
}

fn sorted(all: &[Correction]) -> Vec<String> {
    let mut all: Vec<String> = all.iter().map(|c| format!("{c:?}")).collect();
    all.sort();
    all.dedup();
    all
}

fn same(stick: &Path, wanted: &[Correction], why: &str) {
    let got = read(stick).unwrap_or_else(|p| panic!("{why}: {p:?}"));
    assert_eq!(got.damaged, 0, "{why}");
    assert_eq!(sorted(&got.all), sorted(wanted), "{why}");
}

#[test]
fn many_devices() {
    for seed in seeds(0, 12) {
        let mut rng = Rng(seed);
        let stick = Folder::new("devices");
        assert_eq!(read(&stick), Ok(Corrections::default()));
        let mut there: Vec<Correction> = vec![];
        for (step, new) in some(&mut rng, 60, &DEVICES).into_iter().enumerate() {
            add(&stick, &new).unwrap();
            there.push(new);
            if rng.chance(15) {
                let again = *rng.pick(&there);
                add(&stick, &again).unwrap();
            }
            if rng.chance(15) {
                // Some known, some unknown, some of other devices, some that were never on this stick.
                let device = Device(*rng.pick(&DEVICES));
                let mut known: Vec<_> = there.iter().filter(|_| rng.chance(60)).copied().collect();
                known.extend(some(&mut rng, 3, &DEVICES).iter().map(|c| Correction { count: c.count + 1000, ..*c }));
                clear(&stick, device, &known).unwrap();
                there.retain(|c| c.by != device || !known.contains(c));
            }
            same(&stick, &there, &format!("seed {seed}, step {step}"));
        }
    }
}

#[test]
fn odd_corrections_come_back() {
    let mut rng = Rng(5);
    let id = rng.id();
    let grid = |bpm, first| What::Grid(Some(Grid { bpm, first, bar: false }));
    let kinds = [
        grid(1.0, 0.0),
        grid(1000.0, 1e9),
        grid(120.0, 5e-324),
        What::Grid(None),
        What::Key(None),
        What::Found(Field::Grid),
        What::Found(Field::Key),
    ];
    for count in [1, u64::from(u32::MAX) + 1, i64::MAX as u64, u64::MAX] {
        for what in kinds {
            let stick = Folder::new("odd");
            let one = Correction { id, what, count, by: Device(3) };
            add(&stick, &one).unwrap();
            same(&stick, &[one], &format!("{one:?}"));
            clear(&stick, Device(3), &[one]).unwrap();
            same(&stick, &[], &format!("{one:?}"));
        }
    }
}

/// Only exactly the same correction is known. One with another count, song or word is not.
#[test]
fn clear_keeps_what_only_looks_known() {
    let mut rng = Rng(6);
    let one = Correction { id: rng.id(), what: What::Key(None), count: 7, by: Device(3) };
    let nearly = [
        Correction { count: 8, ..one },
        Correction { count: 6, ..one },
        Correction { id: rng.id(), ..one },
        Correction { by: Device(4), ..one },
        Correction { what: What::Grid(None), ..one },
        Correction { what: What::Found(Field::Key), ..one },
    ];
    for known in nearly {
        let stick = Folder::new("nearly");
        add(&stick, &one).unwrap();
        clear(&stick, Device(3), &[known]).unwrap();
        clear(&stick, Device(4), &[one]).unwrap();
        clear(&stick, Device(3), &[]).unwrap();
        same(&stick, &[one], &format!("known is {known:?}"));
    }
}

/// Rule 31: a device touches no file of another one.
#[test]
fn each_device_has_its_own_files() {
    let mut rng = Rng(31);
    let stick = Folder::new("own");
    let mut owner = std::collections::BTreeMap::<PathBuf, Device>::new();
    let mut before = files(&stick);
    for new in some(&mut rng, 80, &DEVICES) {
        add(&stick, &new).unwrap();
        let after = files(&stick);
        for (name, bytes) in &after {
            if bytes.is_some() && before.get(name) != Some(bytes) {
                assert_eq!(*owner.entry(name.clone()).or_insert(new.by), new.by, "{name:?} belongs to two devices");
            }
        }
        for (name, bytes) in &before {
            if bytes.is_some() && !after.contains_key(name) {
                assert_eq!(owner[name], new.by, "{name:?} of another device is gone");
            }
        }
        before = after;
    }
}

/// `wrong` gets a line when more is lost than one piece, when it isn't counted, or when something new appears.
fn check(stick: &Path, all: &[Correction], may_lose: usize, why: &str, wrong: &mut Vec<String>) -> Corrections {
    let got = match read(stick) {
        Ok(got) => got,
        Err(problem) => {
            wrong.push(format!("{why}: {problem:?}"));
            return Corrections::default();
        }
    };
    let lost = all.iter().filter(|c| !got.all.contains(c)).count();
    if got.all.iter().any(|c| !all.contains(c)) {
        wrong.push(format!("{why}: a correction that nobody made"));
    }
    if lost > may_lose {
        wrong.push(format!("{why}: {lost} of {} are lost", all.len()));
    }
    if lost > 0 && got.damaged == 0 {
        wrong.push(format!("{why}: {lost} are lost and nobody is told"));
    }
    got
}

fn show(wrong: &[String]) {
    assert!(wrong.is_empty(), "{} times wrong, for example {:#?}", wrong.len(), &wrong[..wrong.len().min(12)]);
}

/// Rule 31: a damaged one is left out and counted, and all others are still read.
#[test]
fn one_changed_byte_loses_one_correction() {
    let mut wrong = vec![];
    for seed in 0..4 {
        let mut rng = Rng(seed);
        let stick = Folder::new("flip");
        let all = some(&mut rng, 12, &DEVICES[..3]);
        all.iter().for_each(|c| add(&stick, c).unwrap());
        let whole = files(&stick);
        for (name, bytes) in &whole {
            let Some(bytes) = bytes else { continue };
            for at in 0..bytes.len() {
                let mut changed = bytes.clone();
                changed[at] ^= if rng.chance(50) { 1 << rng.below(8) } else { 1 + rng.below(255) as u8 };
                std::fs::write(stick.join(name), changed).unwrap();
                check(&stick, &all, 1, &format!("seed {seed}, {name:?}, byte {at} of {}", bytes.len()), &mut wrong);
            }
            std::fs::write(stick.join(name), bytes).unwrap();
        }
    }
    show(&wrong);
}

/// The same with every file of a device damaged at the same place, so that no other copy of that piece helps.
#[test]
fn the_same_changed_byte_in_every_file_of_a_device() {
    let mut wrong = vec![];
    let mut lost = 0;
    for seed in seeds(2, 6) {
        let mut rng = Rng(seed);
        let stick = Folder::new("flips");
        let mut mine = std::collections::BTreeSet::new();
        let mut all = vec![];
        for device in [1, 2] {
            let before = files(&stick);
            let new = some(&mut rng, 3 + (seed % 4) as usize, &[device]);
            new.iter().for_each(|c| add(&stick, c).unwrap());
            all.extend(new);
            if device == 2 {
                mine.extend(files(&stick).into_keys().filter(|name| !before.contains_key(name)));
            }
        }
        let whole = files(&stick);
        let longest = mine.iter().map(|name| whole[name].as_ref().unwrap().len()).max().unwrap();
        for at in 0..longest {
            let change = 1 << rng.below(8);
            for name in &mine {
                let mut bytes = whole[name].clone().unwrap();
                if let Some(byte) = bytes.get_mut(at) {
                    *byte ^= change;
                }
                std::fs::write(stick.join(name), bytes).unwrap();
            }
            let why = format!("seed {seed}, byte {at} of {longest} in {mine:?}");
            let got = check(&stick, &all, 1, &why, &mut wrong);
            lost += all.len() - all.iter().filter(|c| got.all.contains(c)).count();
        }
    }
    show(&wrong);
    assert!(lost > 0, "nothing was ever lost, so this test sees nothing");
}

/// A cut file may lose what was in it, and nothing else. The device goes on writing afterwards.
#[test]
fn a_cut_file() {
    let mut wrong = vec![];
    for seed in 10..12 {
        let mut rng = Rng(seed);
        let stick = Folder::new("cut");
        let all = some(&mut rng, 12, &DEVICES[..3]);
        let mut owner = std::collections::BTreeMap::<PathBuf, Vec<Correction>>::new();
        let mut before = Files::new();
        for one in &all {
            add(&stick, one).unwrap();
            let after = files(&stick);
            for (name, bytes) in after.iter().filter(|(name, bytes)| before.get(*name) != Some(bytes)) {
                if bytes.is_some() {
                    owner.entry(name.clone()).or_default().push(*one);
                }
            }
            before = after;
        }
        for (name, bytes) in &before {
            let Some(bytes) = bytes else { continue };
            for length in (0..bytes.len()).step_by(5).chain([bytes.len() - 1]) {
                let why = format!("seed {seed}, {name:?} cut to {length} of {}", bytes.len());
                put(&stick, &before);
                std::fs::write(stick.join(name), &bytes[..length]).unwrap();
                let got = check(&stick, &all, owner[name].len(), &why, &mut wrong);
                let new = Correction { count: 5000, by: owner[name][0].by, ..all[0] };
                add(&stick, &new).unwrap_or_else(|p| panic!("{why}: {p:?}"));
                let later = read(&stick).unwrap();
                if !later.all.contains(&new) || got.all.iter().any(|c| !later.all.contains(c)) {
                    wrong.push(format!("{why}: adding one more loses something"));
                }
            }
        }
    }
    show(&wrong);
}

/// Rule 32. A piece that can't be read is not in the library of the Mac, so `clear` must not throw it away in silence.
#[test]
fn clear_with_a_damaged_piece() {
    let mut rng = Rng(32);
    let stick = Folder::new("clear");
    let all = some(&mut rng, 10, &[7]);
    all.iter().for_each(|c| add(&stick, c).unwrap());
    let whole = files(&stick);
    for (name, bytes) in &whole {
        let Some(bytes) = bytes else { continue };
        put(&stick, &whole);
        let mut changed = bytes.clone();
        *changed.last_mut().unwrap() ^= 1;
        std::fs::write(stick.join(name), changed).unwrap();
        let before = read(&stick).unwrap();
        let known = &before.all[..before.all.len() / 2];
        clear(&stick, Device(7), known).unwrap();
        let after = read(&stick).unwrap();
        let wanted: Vec<_> = before.all.iter().filter(|c| !known.contains(c)).copied().collect();
        assert_eq!(sorted(&after.all), sorted(&wanted), "{name:?}");
        assert_eq!(after.damaged, before.damaged, "{name:?}: the owner is no longer told");
    }
}

/// Corrections and the library are on the same stick, and must not harm each other.
#[test]
fn next_to_a_library() {
    let mut rng = Rng(7);
    for shelf in shelves() {
        let stick = Folder::new("both");
        let mut there = vec![];
        for number in 1..8 {
            let library = crate::common::library(&mut rng, number, 5);
            let new =
                some(&mut rng, 5, &DEVICES).into_iter().map(|c| Correction { count: c.count + 100 * number, ..c });
            for new in new {
                add(&stick, &new).unwrap();
                there.push(new);
            }
            shelf.publish(&stick, &library).unwrap();
            same(&stick, &there, shelf.name());
            let known: Vec<_> = there.iter().filter(|_| rng.chance(50)).copied().collect();
            for device in DEVICES {
                clear(&stick, Device(device), &known).unwrap();
            }
            there.retain(|c| !known.contains(c));
            same(&stick, &there, shelf.name());
            assert!(shelf.read(&stick).unwrap().library == library, "{}", shelf.name());
        }
    }
}

/// Rule 24, with the plainest way to find the last word.
#[test]
fn the_last_word_wins_from_the_stick() {
    for seed in seeds(1, 30) {
        let mut rng = Rng(seed);
        let stick = Folder::new("settle");
        let mut all = some(&mut rng, 25, &DEVICES);
        // Two devices that didn't know each other can use the same count.
        all.extend(all.clone().iter().filter(|c| c.by != Device(5)).map(|c| Correction {
            what: what(&mut rng),
            by: Device(5),
            ..*c
        }));
        while !all.is_empty() && rng.chance(98) {
            let next = all.swap_remove(rng.below(all.len()));
            add(&stick, &next).unwrap();
        }
        let all = read(&stick).unwrap().all;
        for (&(id, field), won) in &settle(all.iter().copied()) {
            let same_field = all.iter().filter(|c| c.id == id && c.what.field() == field);
            let best = same_field.max_by_key(|c| (c.count, c.by.0)).unwrap();
            assert_eq!(won, best, "seed {seed}");
        }
    }
}

#[test]
fn clear_without_any_corrections() {
    let stick = Folder::new("none");
    assert_eq!(clear(&stick, Device(1), &[]), Ok(()));
    let gone = clear(&stick.join("STICK"), Device(1), &[]);
    assert!(matches!(gone, Ok(()) | Err(Problem::Stick(_))), "{gone:?}");
    assert!(files(&stick).is_empty(), "nothing to do, so nothing to write");
}
