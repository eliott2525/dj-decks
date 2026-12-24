//! Rules 27 and 28 for the first way: cut, changed and missing files.

use crate::common::{Files, Folder, Rng, files, library, put, seeds};
use library_store::{Problem, Read, shelves};
use library_types::Library;
use std::path::PathBuf;

/// What is on a stick after some libraries, one after the other. The last one is the newest.
struct Published {
    stick: Folder,
    all: Vec<Library>,
    files: Files,
    /// Whether `older` is right: what it is, and what it says.
    fits: fn(bool, bool) -> bool,
}

fn publish(seed: u64, songs: usize, times: u64) -> Published {
    let mut rng = Rng(seed);
    let stick = Folder::new("damage");
    let all: Vec<Library> = (1..=times).map(|number| library(&mut rng, number, songs)).collect();
    for library in &all {
        shelves()[0].publish(&stick, library).unwrap();
    }
    let files = files(&stick);
    Published { stick, all, files, fits: |is, says| is == says }
}

impl Published {
    fn names(&self) -> Vec<PathBuf> {
        self.files.iter().filter(|(_, bytes)| bytes.is_some()).map(|(name, _)| name.clone()).collect()
    }

    /// Puts these files on the stick and reads them. Says what is wrong with the answer.
    fn read(&self, files: &Files) -> Result<Result<Read, Problem>, String> {
        put(&self.stick, files);
        let read = shelves()[0].read(&self.stick);
        match &read {
            Ok(read) => match self.all.iter().rposition(|one| *one == read.library) {
                None => return Err("a library that was never published".into()),
                Some(at) if !(self.fits)(at + 1 < self.all.len(), read.older) => {
                    return Err(format!("library {} of {} with older = {}", at + 1, self.all.len(), read.older));
                }
                Some(_) => {}
            },
            Err(Problem::Damaged(_)) => {}
            Err(other) => return Err(format!("{other:?} in place of Damaged")),
        }
        Ok(read)
    }

    fn check(&self, what: &str, files: &Files, wrong: &mut Vec<String>) {
        if let Err(why) = self.read(files) {
            wrong.push(format!("{what}: {why}"));
        }
    }
}

fn show(wrong: &[String]) {
    assert!(wrong.is_empty(), "{} times wrong, for example {:#?}", wrong.len(), &wrong[..wrong.len().min(12)]);
}

/// Every byte of a small library, and some of a larger one.
#[test]
fn one_changed_byte() {
    for (seed, songs, times) in [(1, 0, 1), (2, 2, 1), (3, 2, 2), (4, 2, 3), (5, 300, 2)] {
        let on = publish(seed, songs, times);
        let mut rng = Rng(seed);
        let mut wrong = vec![];
        for name in on.names() {
            let long = on.files[&name].as_ref().unwrap().len();
            let places: Vec<usize> =
                if long < 3000 { (0..long).collect() } else { (0..400).map(|_| rng.below(long)).collect() };
            for at in places {
                let mut files = on.files.clone();
                let change = if rng.chance(50) { 1 << rng.below(8) } else { 1 + rng.below(255) as u8 };
                files.get_mut(&name).unwrap().as_mut().unwrap()[at] ^= change;
                on.check(&format!("{times} published, {name:?}, byte {at} of {long} ^ {change}"), &files, &mut wrong);
            }
        }
        show(&wrong);
    }
}

#[test]
fn a_cut_or_longer_file() {
    for (seed, songs, times) in [(11, 0, 1), (12, 2, 1), (13, 2, 2), (14, 2, 3), (15, 300, 2)] {
        let on = publish(seed, songs, times);
        let mut rng = Rng(seed);
        let mut wrong = vec![];
        for name in on.names() {
            let bytes = on.files[&name].clone().unwrap();
            let mut lengths: Vec<usize> = if bytes.len() < 1500 {
                (0..bytes.len()).collect()
            } else {
                (0..200).map(|_| rng.below(bytes.len())).collect()
            };
            lengths.extend([0, 1, bytes.len() - 1, bytes.len() / 2]);
            lengths.extend([512, 4096, 32768].map(|block| bytes.len() / block * block));
            for length in lengths {
                if length == bytes.len() {
                    continue;
                }
                let mut files = on.files.clone();
                files.insert(name.clone(), Some(bytes[..length].to_vec()));
                on.check(
                    &format!("{times} published, {name:?} cut to {length} of {}", bytes.len()),
                    &files,
                    &mut wrong,
                );
                // A power cut often leaves the right length with zeros in it.
                let mut zeros = bytes[..length].to_vec();
                zeros.resize(bytes.len(), 0);
                if zeros != bytes {
                    files.insert(name.clone(), Some(zeros));
                    on.check(&format!("{times} published, {name:?}, zeros from {length}"), &files, &mut wrong);
                }
            }
            for more in [vec![0], vec![7; 600], bytes.clone()] {
                let mut files = on.files.clone();
                files.insert(name.clone(), Some([bytes.clone(), more].concat()));
                on.check(&format!("{times} published, {name:?} is longer"), &files, &mut wrong);
            }
        }
        show(&wrong);
    }
}

/// Reads without each group of `least` up to `most` files.
fn without(least: u32, most: u32, fits: fn(bool, bool) -> bool) {
    let mut wrong = vec![];
    for times in 1..5 {
        let on = Published { fits, ..publish(20 + times, 3, times) };
        let names = on.names();
        for missing in (1..(1usize << names.len()) - 1).filter(|m| (least..=most).contains(&m.count_ones())) {
            let mut files = on.files.clone();
            let gone: Vec<_> = (0..names.len()).filter(|i| missing >> i & 1 == 1).map(|i| &names[i]).collect();
            gone.iter().for_each(|name| _ = files.remove(*name));
            on.check(&format!("{times} published, without {gone:?} of {names:?}"), &files, &mut wrong);
        }
    }
    show(&wrong);
}

#[test]
fn a_missing_file() {
    without(1, 1, |is, says| is == says);
}

/// When the newest copy and the note are both gone, nothing on the stick can say that there was a newer library. So
/// `older` isn't looked at. Without all of them there is nothing left to notice, so that case is left out.
#[test]
fn several_missing_files() {
    without(2, u32::MAX, |_, _| true);
}

/// Several things at once: only the contents count, not `older`.
#[test]
fn random_damage() {
    for seed in seeds(0, 30) {
        let on = publish(seed, 5, 1 + seed % 4);
        let mut rng = Rng(seed);
        for _ in 0..60 {
            let mut files = on.files.clone();
            for _ in 0..1 + rng.below(4) {
                let name = rng.pick(&on.names()).clone();
                let other = files.get(rng.pick(&on.names())).cloned().flatten().unwrap_or_default();
                let Some(Some(bytes)) = files.get_mut(&name) else { continue };
                let (from, to) = (rng.below(bytes.len()), rng.below(bytes.len()));
                match rng.below(6) {
                    0 => bytes.truncate(from),
                    1 => bytes.iter_mut().skip(from).take(512).for_each(|byte| *byte = 0),
                    2 => bytes.iter_mut().skip(from).take(to).for_each(|byte| *byte = rng.next() as u8),
                    3 => bytes[from.min(to)..from.max(to)].reverse(),
                    4 => bytes.clear(),
                    // Half of this file, half of another one, as a mixed up FAT table does.
                    _ => {
                        bytes.truncate(from);
                        bytes.extend(other.iter().skip(from));
                    }
                }
            }
            put(&on.stick, &files);
            if let Ok(read) = shelves()[0].read(&on.stick) {
                assert!(on.all.contains(&read.library), "seed {seed}: a library that was never published");
            }
        }
    }
}

/// One changed byte in each of two files, which are both still there. An older library must always say so. With this much
/// damage, the last one may say it too.
#[test]
fn one_changed_byte_in_two_files() {
    let on = Published { fits: |is, says| says || !is, ..publish(40, 1, 2) };
    let mut wrong = vec![];
    for (i, one) in on.names().iter().enumerate() {
        for two in &on.names()[i + 1..] {
            let long = |name| on.files[name].as_ref().unwrap().len();
            for (a, b) in (0..long(one)).flat_map(|a| (0..long(two)).step_by(7).map(move |b| (a, b))) {
                if a % 7 != 0 && b % 49 != 0 {
                    continue;
                }
                let mut files = on.files.clone();
                files.get_mut(one).unwrap().as_mut().unwrap()[a] ^= 1;
                files.get_mut(two).unwrap().as_mut().unwrap()[b] ^= 1;
                on.check(&format!("{one:?} byte {a}, {two:?} byte {b}"), &files, &mut wrong);
            }
        }
    }
    show(&wrong);
}

/// The Mac repairs a damaged stick by publishing again.
#[test]
fn publishing_on_a_damaged_stick() {
    for seed in seeds(1, 15) {
        let on = publish(seed, 5, 1 + seed % 3);
        let mut rng = Rng(seed);
        for _ in 0..20 {
            let mut files = on.files.clone();
            for name in on.names() {
                let bytes = files.get_mut(&name).unwrap().as_mut().unwrap();
                match rng.below(4) {
                    0 => bytes.truncate(bytes.len() / 2),
                    1 if !bytes.is_empty() => {
                        let at = rng.below(bytes.len());
                        bytes[at] ^= 64;
                    }
                    2 => _ = files.remove(&name),
                    _ => {}
                }
            }
            put(&on.stick, &files);
            let new = library(&mut rng, 1000, 5);
            shelves()[0].publish(&on.stick, &new).unwrap_or_else(|p| panic!("seed {seed}: {p:?}"));
            let read = shelves()[0].read(&on.stick).unwrap_or_else(|p| panic!("seed {seed}: {p:?}"));
            assert!(read.library == new && !read.older, "seed {seed}");
        }
    }
}

/// After damage to the newest copy, the one before it is still there, as `older` promises.
#[test]
fn the_copy_before_is_used() {
    let on = publish(300, 5, 3);
    let mut found = 0;
    for name in on.names() {
        let mut files = on.files.clone();
        files.get_mut(&name).unwrap().as_mut().unwrap().truncate(10);
        if let Ok(Ok(read)) = on.read(&files) {
            found += usize::from(read.older);
        }
    }
    assert!(found > 0, "no damage at all leads to the older copy");
}
