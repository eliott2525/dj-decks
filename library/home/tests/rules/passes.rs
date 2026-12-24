//! Rule A12: first everything without the AI model, and then only the model. Here two fakes stand for the beat finder.

use crate::common::{Fake, Short, folder, put, wav};
use decks_analyse::{Analyser, Pace, beats_version};
use decks_home::{Entry, Home, Report};
use decks_types::{AudioId, Field, Grid, Key, What};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

fn filled(name: &str, count: u32) -> (PathBuf, Home, Vec<AudioId>) {
    let folder = folder(name);
    for number in 0..count {
        put(&folder, &format!("music/{number:03}.wav"), &wav(number));
    }
    let mut home = Home::open(&folder.join("library")).unwrap();
    let ids = home.look(&folder.join("music")).unwrap().new;
    (folder, home, ids)
}

fn prepare(home: &mut Home, analysers: &[&dyn Analyser]) -> Report {
    crate::common::prepare(home, analysers)
}

fn listens(home: &Home) -> Vec<AudioId> {
    home.waiting("beats", beats_version(true)).unwrap()
}

/// The second pass asks only the model, once for each song. What is finished is never made again, also not by a run
/// without the model, and also not when a folder comes in between.
#[test]
fn the_model_comes_second_and_nothing_is_made_twice() {
    let (folder, mut home, ids) = filled("two-passes", 5);
    let (quick, key, wave) = (Fake::beats(beats_version(false), 120.0), Fake::key(1, 9), Fake::wave(1));
    let model = Fake::beats(beats_version(true), 121.0);
    let first: [&dyn Analyser; 3] = [&quick, &key, &wave];
    assert_eq!(home.waiting("wave", 1).unwrap(), ids, "the oldest first");
    assert_eq!(home.entry(ids[0]).unwrap().unwrap().beats_version, 0);

    assert_eq!(prepare(&mut home, &first).done.len(), 15);
    assert_eq!([&quick, &key, &wave].map(Fake::asked), [5, 5, 5]);
    assert!(home.waiting("wave", 1).unwrap().is_empty());
    assert_eq!(listens(&home), ids);
    let ready = |entry: Entry| entry.missing.is_empty() && entry.shown.grid.unwrap().bpm == 120.0;
    assert!(home.entries().unwrap().into_iter().all(ready));

    // The model is stopped after two songs, and a new folder comes.
    let stop = AtomicBool::new(false);
    let pace = Pace { songs: &|| 1, first: &|| vec![ids[3]] };
    let mut heard = Vec::new();
    let report = home
        .prepare_at(&[&model], 1, &pace, &stop, &mut |step| {
            heard.extend(step.song);
            stop.store(heard.len() == 2, Ordering::Relaxed);
        })
        .unwrap();
    assert!(report.stopped);
    assert_eq!(heard, [ids[3], ids[0]]);
    // One more can be ready before the stop reaches it, and then it isn't thrown away.
    let made = model.asked();
    put(&folder, "more/new.wav", &wav(50));
    let new = home.look(&folder.join("more")).unwrap().new;
    prepare(&mut home, &first);
    assert_eq!([&quick, &key, &wave].map(Fake::asked), [1, 1, 1], "only the new song");
    prepare(&mut home, &[&model]);
    assert_eq!(made + model.asked(), 6);
    assert!(listens(&home).is_empty());
    prepare(&mut home, &first);
    prepare(&mut home, &[&model]);
    assert_eq!([&quick, &key, &wave, &model].map(Fake::asked), [0; 4]);
    for id in ids.iter().chain(&new) {
        let entry = home.entry(*id).unwrap().unwrap();
        assert_eq!((entry.shown.grid.unwrap().bpm, entry.beats_version), (121.0, beats_version(true)));
    }
}

/// Rule A3 across the passes: what failed without the model is tried with it. What failed with it isn't tried again by a
/// run without it, and the answer of the first pass stays.
#[test]
fn a_failure_counts_for_its_pass_and_the_ones_before_it() {
    let (_, mut home, ids) = filled("failed-pass", 2);
    let broken = |version| Fake::new("beats", version, |_| Err("It broke.".into()));
    let (quick, model) = (broken(beats_version(false)), broken(beats_version(true)));
    prepare(&mut home, &[&quick]);
    assert_eq!(home.entry(ids[0]).unwrap().unwrap().beats_version, beats_version(false));
    assert_eq!(listens(&home), ids, "the model has its try");
    prepare(&mut home, &[&model]);
    assert_eq!([&quick, &model].map(Fake::asked), [2, 2]);
    assert!(listens(&home).is_empty());
    prepare(&mut home, &[&quick]);
    prepare(&mut home, &[&model]);
    assert_eq!([&quick, &model].map(Fake::asked), [0, 0]);
    let entry = home.entry(ids[0]).unwrap().unwrap();
    assert!(entry.missing.contains(&("beats".to_string(), Some("It broke.".to_string()))));
    assert_eq!(entry.beats_version, beats_version(true));

    let (_, mut home, ids) = filled("failed-model", 1);
    prepare(&mut home, &[&Fake::beats(beats_version(false), 120.0)]);
    prepare(&mut home, &[&model]);
    let entry = home.entry(ids[0]).unwrap().unwrap();
    assert_eq!(entry.shown.grid.unwrap().bpm, 120.0);
    assert!(listens(&home).is_empty(), "it isn't asked for ever");
}

/// Rules C1 and C2: what the owner sets between the passes stays, and one song read alone is the same as in the list.
#[test]
fn a_correction_between_the_passes_wins_and_one_song_reads_like_all() {
    let (folder, mut home, ids) = filled("between", 5);
    let first: [&dyn Analyser; 3] =
        [&Fake::beats(beats_version(false), 120.0), &Fake::key(1, 9), &Fake::new("wave", 1, |_| Err("No.".into()))];
    prepare(&mut home, &first);
    let grid = Grid { bpm: 99.0, first: 0.05, bar: true };
    home.correct(ids[1], What::Grid(Some(grid))).unwrap();
    home.correct(ids[2], What::Key(Some(Key::new(3, false)))).unwrap();
    home.correct(ids[3], What::Grid(Some(grid))).unwrap();
    home.correct(ids[3], What::Found(Field::Grid)).unwrap();
    prepare(&mut home, &[&Fake::beats(beats_version(true), 121.0)]);
    put(&folder, "music/again.wav", &wav(0));
    std::fs::remove_file(folder.join("music/004.wav")).unwrap();
    home.look(&folder.join("music")).unwrap();

    let list = home.entries().unwrap();
    assert_eq!(list.len(), 5);
    for entry in &list {
        assert_eq!(home.entry(entry.song.id).unwrap().as_ref(), Some(entry));
    }
    let shown = |n: usize| home.entry(ids[n]).unwrap().unwrap().shown;
    assert_eq!((shown(1).grid, shown(1).grid_by_owner), (Some(grid), true));
    assert_eq!((shown(2).key, shown(2).grid.unwrap().bpm), (Some(Key::new(3, false)), 121.0));
    assert_eq!((shown(3).grid.unwrap().bpm, shown(3).grid_by_owner), (121.0, false), "the owner took it back");
    assert_eq!(home.entry(AudioId([7; 16])).unwrap(), None);
}
