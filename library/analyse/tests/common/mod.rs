//! Small music files and made-up analysers, shared by the tests.
#![allow(dead_code, unused_imports)]

mod sound;

use deck_core::{SILENCE, Track};
use decks_analyse::{Analyser, Answer, Job, News, identify, run};
use decks_types::{Grid, Key};
pub use sound::{Rng, chunk, music, wav};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// An empty folder for one test. Each test needs another name.
pub fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("analyse {name}"));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder.canonicalize().unwrap()
}

/// A test file of the engine's decoder.
pub fn engine_file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine/decode/tests/files").join(name)
}

pub fn put(folder: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = folder.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    path
}

/// The sound of song `number`, from 1. The first number in it says which one it is.
pub fn song(number: i16) -> Vec<u8> {
    wav(44_100, &vec![number; 400 + 2 * number as usize], &[], &[])
}

pub fn which(track: &Track) -> i16 {
    let mut first = [SILENCE];
    assert_eq!(track.read(0, &mut first), 0, "the track isn't ready");
    (first[0][0] * 32768.0).round() as i16
}

/// A job for a file that is there.
pub fn job(file: &Path, analysers: usize) -> Job {
    let identity = identify(file).unwrap();
    let missing = (0..analysers).collect();
    Job { id: identity.id, files: vec![file.into()], seconds: identity.seconds, missing, alone: false }
}

/// Jobs for the songs 1 up to `many`.
pub fn songs(folder: &Path, many: i16, analysers: usize) -> Vec<Job> {
    (1..=many).map(|number| job(&put(folder, &format!("{number}.wav"), &song(number)), analysers)).collect()
}

type Act<'a> = Box<dyn Fn(i16, &AtomicBool) -> Result<Option<Answer>, String> + Sync + 'a>;

/// An analyser that answers what a test wants, and writes down for which songs it was asked.
pub struct Fake<'a> {
    name: &'static str,
    act: Act<'a>,
    asked: Mutex<Vec<i16>>,
}

impl<'a> Fake<'a> {
    pub fn new(
        name: &'static str,
        act: impl Fn(i16, &AtomicBool) -> Result<Option<Answer>, String> + Sync + 'a,
    ) -> Self {
        Fake { name, act: Box::new(act), asked: Mutex::default() }
    }

    /// An analyser that always works.
    pub fn good(name: &'static str) -> Self {
        Fake::new(name, move |song, _| Ok(Some(answer(name, song))))
    }

    /// The songs that it was asked for since the last time, sorted.
    pub fn asked(&self) -> Vec<i16> {
        let mut asked = std::mem::take(&mut *self.asked.lock().unwrap());
        asked.sort();
        asked
    }
}

impl Analyser for Fake<'_> {
    fn name(&self) -> &str {
        self.name
    }

    fn version(&self) -> u32 {
        1
    }

    fn run(&self, track: &Track, stop: &AtomicBool) -> Result<Option<Answer>, String> {
        let song = which(track);
        self.asked.lock().unwrap().push(song);
        (self.act)(song, stop)
    }
}

/// Another answer for each song.
pub fn answer(name: &str, song: i16) -> Answer {
    let odd = song % 2 == 1;
    match name {
        "beats" => {
            let grid = Grid { bpm: 60.1 + f64::from(song), first: f64::from(song) / 7.0, bar: odd };
            Answer::Grid { grid: Some(grid), beats_doubt: odd, bar_doubt: !odd }
        }
        "key" => Answer::Key { key: Some(Key::new((song % 12) as u8, odd)), doubt: odd },
        _ => Answer::Wave(song.to_le_bytes().to_vec()),
    }
}

/// Runs everything, and gives all that was told.
pub fn all_news(jobs: &[Job], analysers: &[&dyn Analyser], threads: usize) -> Vec<News> {
    let mut all = Vec::new();
    let done: Result<(), ()> = run(jobs, analysers, threads, &AtomicBool::new(false), &mut |news| {
        all.push(news);
        Ok(())
    });
    done.unwrap();
    all
}

pub fn wait(what: &str, ready: impl Fn() -> bool) {
    let start = std::time::Instant::now();
    while !ready() {
        assert!(start.elapsed().as_secs() < 20, "nothing happened: {what}");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

pub fn is(flag: &AtomicBool) -> bool {
    flag.load(Ordering::Relaxed)
}
