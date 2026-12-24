//! Rules 15 to 25a together: random actions, next to a very simple model. The model is a map of the newest answers and
//! a list of what the owner said.

use crate::common::{Fake, Folder, Rng, answer, grid, info, prepare, seeds, song, sorted, wav};
use library_prepare::{Answer, Master, identify};
use library_types::{AudioId, Correction, Device, Field, Key, What};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

const NAMES: [&str; 3] = ["beats", "key", "wave"];
const SONGS: i16 = 9;

/// Whether an analyser works for this song. `mood` changes when the owner asks to try again.
fn works(name: &str, song: i16, version: u32, mood: u32) -> bool {
    let number = song as u64 * 1000 + u64::from(version) * 100 + u64::from(mood) * 10 + name.len() as u64;
    Rng(number).below(100) < 75
}

#[derive(Default)]
struct Model {
    /// What is on the disk now, and what was there at the last look.
    files: BTreeMap<PathBuf, i16>,
    seen: BTreeMap<PathBuf, i16>,
    known: BTreeSet<i16>,
    /// The newest answer, with its version and decoder.
    answers: BTreeMap<(i16, &'static str), (Answer, u32, u32)>,
    failed: BTreeMap<(i16, &'static str), (u32, u32)>,
    /// Everything the owner said, with the decoder of that moment.
    said: Vec<(Correction, u32)>,
    number: u64,
}

impl Model {
    /// Songs with a file that is still where it was at the last look.
    fn there(&self) -> BTreeSet<i16> {
        self.seen.iter().filter(|(file, song)| self.files.get(*file) == Some(*song)).map(|(_, song)| *song).collect()
    }

    /// The last word, found with a plain loop.
    fn last(&self, id: AudioId, field: Field) -> Option<(Correction, u32)> {
        let mut last: Option<(Correction, u32)> = None;
        for one in self.said.iter().filter(|(c, _)| c.id == id && c.what.field() == field) {
            if last.is_none_or(|(c, _)| (one.0.count, one.0.by.0) > (c.count, c.by.0)) {
                last = Some(*one);
            }
        }
        last
    }
}

fn what(rng: &mut Rng) -> What {
    match rng.below(7) {
        0..=2 => What::Grid(Some(grid(rng.below(5000) as u32))),
        3 => What::Grid(None),
        4 => What::Key(Some(Key::new(rng.below(12) as u8, rng.chance(50)))),
        5 => What::Key(None),
        _ => What::Found(*rng.pick(&[Field::Grid, Field::Key])),
    }
}

fn check(
    master: &mut Master,
    model: &mut Model,
    ids: &BTreeMap<i16, AudioId>,
    decoder: u32,
    folder: &Folder,
    why: &str,
) {
    let library = master.library().unwrap();
    if model.number > 0 {
        assert_eq!(library.number, model.number + 1, "{why}: the number");
    }
    model.number = library.number;
    // Since the last look, another song can have taken the name of a file. `runs.rs` has a test of its own for that.
    let there = model.there();
    let other = |file: &PathBuf, song: &i16| model.files.get(file).is_some_and(|now| now != song);
    let replaced: BTreeSet<_> =
        model.seen.iter().filter(|(file, song)| other(file, song)).map(|(_, song)| *song).collect();
    let got: Vec<_> = library.songs.iter().map(|song| song.id).collect();
    for (song, id) in ids {
        let times = got.iter().filter(|one| *one == id).count();
        let wanted = usize::from(there.contains(song))..=usize::from(there.contains(song) || replaced.contains(song));
        assert!(wanted.contains(&times), "{why}: song {song} is there {times} times");
    }
    assert!(got.iter().all(|id| ids.values().any(|one| one == id)), "{why}: an unknown song");
    let shown = library.shown(&[]);
    for (song, shown) in library.songs.iter().zip(&shown) {
        let number = *ids.iter().find(|(_, id)| **id == song.id).unwrap().0;
        let found = |name| model.answers.get(&(number, name)).map(|(answer, ..)| answer.clone());
        match found("beats") {
            Some(Answer::Grid { grid, doubt }) => {
                assert_eq!((song.found_grid, song.grid_doubt), (grid, doubt), "{why}: song {number}");
            }
            _ => assert_eq!(song.found_grid, None, "{why}: song {number}"),
        }
        match found("key") {
            Some(Answer::Key { key, doubt }) => {
                assert_eq!((song.found_key, song.key_doubt), (key, doubt), "{why}: song {number}");
            }
            _ => assert_eq!(song.found_key, None, "{why}: song {number}"),
        }
        let wave = found("wave").map(|wave| if let Answer::Wave(bytes) = wave { bytes } else { unreachable!() });
        assert_eq!(master.wave(song.id).unwrap(), wave, "{why}: song {number}");
        let (grid, by_owner) = match model.last(song.id, Field::Grid).map(|(c, _)| c.what) {
            Some(What::Grid(grid)) => (grid, true),
            _ => (song.found_grid, false),
        };
        assert_eq!((shown.grid, shown.grid_by_owner), (grid, by_owner), "{why}: song {number}");
        let (key, by_owner) = match model.last(song.id, Field::Key).map(|(c, _)| c.what) {
            Some(What::Key(key)) => (key, true),
            _ => (song.found_key, false),
        };
        assert_eq!((shown.key, shown.key_by_owner), (key, by_owner), "{why}: song {number}");
    }
    // One correction for each song and field, also for songs whose file is gone.
    let mut last = vec![];
    let everyone: BTreeSet<_> = model.said.iter().map(|(c, _)| c.id).collect();
    for (&id, field) in everyone.iter().flat_map(|id| [(id, Field::Grid), (id, Field::Key)]) {
        last.extend(model.last(id, field).map(|(c, _)| format!("{c:?}")));
        let all = master.history(id, field).unwrap();
        let wanted = model.said.iter().map(|(c, _)| c).filter(|c| c.id == id && c.what.field() == field);
        let text = |c: &Correction| format!("{c:?}");
        assert_eq!(sorted(all.iter().map(text)), sorted(wanted.map(text)), "{why}: the history");
        let own: Vec<_> = all.iter().filter(|c| c.by == Device(1)).map(|c| c.count).collect();
        assert!(own.is_sorted(), "{why}: the oldest comes first: {own:?}");
    }
    let got = library.corrections.iter().map(|c| format!("{c:?}"));
    assert_eq!(sorted(got), sorted(last), "{why}: the corrections that count");
    let other = |id| {
        let old = |field| model.last(id, field).is_some_and(|(c, d)| d != decoder && !matches!(c.what, What::Found(_)));
        old(Field::Grid) || old(Field::Key)
    };
    let mut got = master.from_another_decoder().unwrap();
    got.retain(|id| ids.values().any(|known| known == id));
    let wanted = ids.iter().filter(|(song, id)| model.known.contains(*song) && other(**id)).map(|(_, id)| *id);
    got.retain(|id| ids.iter().any(|(song, one)| one == id && model.known.contains(song)));
    assert_eq!(sorted(got), sorted(wanted), "{why}: from another decoder");
    for song in library.songs.iter().filter(|song| !replaced.iter().any(|one| ids[one] == song.id)) {
        let number = model.files.get(&folder.music().join(&song.place));
        assert_eq!(number.map(|number| ids[number]), Some(song.id), "{why}: what is at {}", song.place);
    }
}

fn play(seed: u64, steps: usize) {
    let mut rng = Rng(seed);
    let folder = Folder::new("actions");
    let ids: BTreeMap<i16, AudioId> = (1..=SONGS)
        .map(|number| {
            let file = folder.join("one.wav");
            fs::write(&file, song(number)).unwrap();
            (number, identify(&file).unwrap().id)
        })
        .collect();
    let mut model = Model::default();
    let (mut decoder, mood) = (1, AtomicU32::new(0));
    let mut versions = [1; 3];
    let open = |decoder| Master::open_with_decoder(&folder.join("master"), Device(1), decoder).unwrap();
    let mut master = open(decoder);
    let mut from_players = 0;
    let mut log = vec![];
    for step in 0..steps {
        let did = rng.below(12);
        log.push(did);
        let why = format!("seed {seed}, step {step}, actions {log:?}");
        match did {
            // A new file, a copy, new tags for an old name, or an old song that comes back.
            0 | 1 => {
                for _ in 0..1 + rng.below(3) {
                    let number = 1 + rng.below(SONGS as usize) as i16;
                    let name = format!("{}{}.wav", rng.pick(&["", "a/", "b/c/"]), rng.below(12));
                    let file = folder.music().join(name);
                    fs::create_dir_all(file.parent().unwrap()).unwrap();
                    let tags = info([&format!("T{step}"), "Zorvane", "", ""]);
                    let tags = if rng.chance(50) { tags } else { vec![] };
                    let samples = vec![number; 400 + 2 * number as usize];
                    fs::write(&file, wav(44_100, &samples, &tags, &[])).unwrap();
                    model.files.insert(file, number);
                }
            }
            // A new name or folder. It can take the name of another file.
            2 | 3 if !model.files.is_empty() => {
                let from = rng.pick(&model.files.keys().cloned().collect::<Vec<_>>()).clone();
                let to = folder.music().join(format!("{}m{}.wav", rng.pick(&["", "a/", "d/"]), rng.below(5)));
                fs::create_dir_all(to.parent().unwrap()).unwrap();
                fs::rename(&from, &to).unwrap();
                let number = model.files.remove(&from).unwrap();
                model.files.insert(to, number);
            }
            4 if !model.files.is_empty() => {
                let file = rng.pick(&model.files.keys().cloned().collect::<Vec<_>>()).clone();
                fs::remove_file(&file).unwrap();
                model.files.remove(&file);
            }
            5..=7 => {
                let scan = master.scan(&folder.music()).unwrap();
                let now: BTreeSet<i16> = model.files.values().copied().collect();
                let id = |songs: Vec<i16>| sorted(songs.into_iter().map(|song| ids[&song]));
                assert_eq!(sorted(scan.new), id(now.difference(&model.known).copied().collect()), "{why}: new");
                let gone: BTreeSet<_> = scan.gone.iter().copied().collect();
                for song in &model.known {
                    let is_new = model.seen.values().any(|old| old == song) && !now.contains(song);
                    assert!(!is_new || gone.contains(&ids[song]), "{why}: song {song} is gone");
                    assert!(!now.contains(song) || !gone.contains(&ids[song]), "{why}: song {song} isn't gone");
                }
                assert_eq!(scan.unreadable, [], "{why}");
                model.known.extend(&now);
                model.seen = model.files.clone();
                if rng.chance(60) {
                    run(&mut master, &mut model, &mut rng, &ids, versions, decoder, &mood, &why);
                }
            }
            8 => {
                versions[rng.below(3)] += 1;
            }
            9 | 10 => {
                if rng.chance(60) && !model.known.is_empty() {
                    let song = *rng.pick(&model.known.iter().copied().collect::<Vec<_>>());
                    let what = what(&mut rng);
                    let made = master.correct(ids[&song], what).unwrap();
                    let count = 1 + model.said.iter().map(|(c, _)| c.count).max().unwrap_or(0);
                    assert_eq!(made, Correction { id: ids[&song], what, count, by: Device(1) }, "{why}");
                    model.said.push((made, decoder));
                } else {
                    // From a stick: new ones, old ones again, and some for songs that the Mac never saw.
                    let mut all = vec![];
                    let mut new = vec![];
                    for _ in 0..rng.below(5) {
                        if rng.chance(30) && !model.said.is_empty() {
                            all.push(rng.pick(&model.said).0);
                            continue;
                        }
                        // Two different ones never have the same count and device.
                        from_players += rng.below(3) as u64 + 1;
                        let id =
                            if rng.chance(90) { ids[&(1 + rng.below(9) as i16)] } else { AudioId([seed as u8; 16]) };
                        // Often, players that didn't know each other use the same count for the same song.
                        for by in (2..5).filter(|_| rng.chance(60)).map(Device).collect::<Vec<_>>() {
                            let one = Correction { id, what: what(&mut rng), count: from_players, by };
                            all.extend([one, one].iter().take(1 + rng.below(2)));
                            new.push(one);
                        }
                    }
                    for list in [&mut all, &mut new] {
                        for i in (1..list.len()).rev() {
                            list.swap(i, rng.below(i + 1));
                        }
                    }
                    let text = |c: &Correction| format!("{c:?}");
                    let got = master.take(&all).unwrap();
                    assert_eq!(sorted(got.iter().map(text)), sorted(new.iter().map(text)), "{why}: which are new");
                    model.said.extend(new.into_iter().map(|c| (c, decoder)));
                }
            }
            _ => {
                if rng.chance(30) {
                    master.forget_failures().unwrap();
                    model.failed.clear();
                    mood.fetch_add(1, Ordering::Relaxed);
                }
                decoder += u32::from(rng.chance(30));
                drop(master);
                master = open(decoder);
            }
        }
        check(&mut master, &mut model, &ids, decoder, &folder, &why);
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    master: &mut Master,
    model: &mut Model,
    rng: &mut Rng,
    ids: &BTreeMap<i16, AudioId>,
    versions: [u32; 3],
    decoder: u32,
    mood: &AtomicU32,
    why: &str,
) {
    let fakes = [0, 1, 2].map(|i| {
        Fake::new(NAMES[i], versions[i], move |song, version| {
            if works(NAMES[i], song, version, mood.load(Ordering::Relaxed)) {
                return Ok(answer(NAMES[i], song, version, decoder));
            }
            if song % 2 == 0 { Err("it failed".into()) } else { panic!("it broke") }
        })
    });
    let mut used: Vec<&Fake> = fakes.iter().collect();
    if rng.chance(40) {
        used.remove(rng.below(3));
    }
    let report = prepare(master, &used, 1 + rng.below(4));
    let (mut done, mut failed, mut kept) = (vec![], vec![], 0);
    for fake in &used {
        let ran = fake.ran();
        for &song in &model.there() {
            let one = (song, fake.name);
            let times = ran.iter().filter(|other| **other == song).count();
            let fresh = model.answers.get(&one).is_some_and(|(_, v, d)| (*v, *d) == (fake.version, decoder));
            // The rules don't say whether another decoder is a reason to try a failure again. Both are fine here.
            let wanted = match model.failed.get(&one) {
                _ if fresh => 0..=0,
                Some((version, old)) if *version == fake.version => 0..=usize::from(*old != decoder),
                _ => 1..=1,
            };
            assert!(wanted.contains(&times), "{why}: {} ran {times} times for song {song}", fake.name);
            kept += usize::from(fresh);
            if times == 0 {
                continue;
            }
            if works(fake.name, song, fake.version, mood.load(Ordering::Relaxed)) {
                let new = answer(fake.name, song, fake.version, decoder);
                model.answers.insert(one, (new, fake.version, decoder));
                model.failed.remove(&one);
                done.push((ids[&song], fake.name.to_string()));
            } else {
                model.failed.insert(one, (fake.version, decoder));
                failed.push((ids[&song], fake.name.to_string()));
            }
        }
        assert!(ran.iter().all(|song| model.there().contains(song)), "{why}: a song that isn't there");
    }
    assert_eq!(sorted(report.done), sorted(done), "{why}: done");
    let told: BTreeSet<_> = report.failed.into_iter().map(|(id, name, _)| (id, name)).collect();
    assert!(failed.iter().all(|one| told.contains(one)), "{why}: failed {told:?}, and not {failed:?}");
    assert_eq!((report.kept, report.stopped), (kept, false), "{why}: kept");
}

#[test]
fn random_actions_1() {
    seeds(0, 8).for_each(|seed| play(seed, 60));
}

#[test]
fn random_actions_2() {
    seeds(1, 8).for_each(|seed| play(seed, 60));
}

/// Few actions, many times: the examples are shorter.
#[test]
fn short_random_actions() {
    seeds(2, 40).for_each(|seed| play(seed, 12));
}
