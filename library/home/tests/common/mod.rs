//! Made-up files and made-up analysers, shared by the tests.
#![allow(dead_code)]

use deck_core::Track;
use decks_analyse::{Analyser, Answer};
use decks_home::{Home, Problem, Report, Scan};
use decks_types::{Grid, Key, Library};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// An empty folder for one test. Each test needs another name.
pub fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder.canonicalize().unwrap()
}

/// A test file of the engine's decoder.
pub fn engine_file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine/decode/tests/files").join(name)
}

/// A mono WAV of 0.1 seconds. Each number gives another sound.
pub fn wav(number: u32) -> Vec<u8> {
    let sound = (0..4410_u32).map(|n| (n.wrapping_mul(number.wrapping_mul(2_654_435_761) | 1) >> 18) as i16);
    let data: Vec<u8> = sound.flat_map(i16::to_le_bytes).collect();
    let mut file = b"RIFF".to_vec();
    file.extend((36 + data.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(44_100_u32.to_le_bytes());
    file.extend(88_200_u32.to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    file
}

pub fn put(folder: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = folder.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    path
}

type Run = Box<dyn Fn(&Track) -> Result<Answer, String> + Sync>;

/// An analyser that answers what a test wants, and counts how often it was asked.
pub struct Fake {
    pub name: &'static str,
    pub version: u32,
    pub run: Run,
    pub asked: AtomicUsize,
}

impl Fake {
    pub fn new(
        name: &'static str,
        version: u32,
        run: impl Fn(&Track) -> Result<Answer, String> + Sync + 'static,
    ) -> Fake {
        Fake { name, version, run: Box::new(run), asked: AtomicUsize::new(0) }
    }

    pub fn beats(version: u32, bpm: f64) -> Fake {
        let grid = Some(Grid { bpm, first: 0.1, bar: false });
        Fake::new("beats", version, move |_| Ok(Answer::Grid { grid, beats_doubt: true, bar_doubt: true }))
    }

    pub fn key(version: u32, tonic: u8) -> Fake {
        Fake::new("key", version, move |_| Ok(Answer::Key { key: Some(Key::new(tonic, true)), doubt: false }))
    }

    pub fn wave(version: u32) -> Fake {
        Fake::new("wave", version, move |track| Ok(Answer::Wave(decks_wave::draw(track).to_bytes())))
    }

    /// How often it was asked since the last time.
    pub fn asked(&self) -> usize {
        self.asked.swap(0, Ordering::Relaxed)
    }
}

impl Analyser for Fake {
    fn name(&self) -> &str {
        self.name
    }

    fn version(&self) -> u32 {
        self.version
    }

    fn run(&self, track: &Track, _: &AtomicBool) -> Result<Option<Answer>, String> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        (self.run)(track).map(Some)
    }
}

pub fn prepare(home: &mut Home, analysers: &[&dyn Analyser]) -> Report {
    home.prepare(analysers, 3, &AtomicBool::new(false), &mut |_, _, _| {}).unwrap()
}

/// Shorter names for the tests.
pub trait Short {
    fn look(&mut self, folder: &Path) -> Result<Scan, Problem>;
    /// What a stick would get.
    fn library(&self) -> Library;
}

impl Short for Home {
    fn look(&mut self, folder: &Path) -> Result<Scan, Problem> {
        self.scan(folder, false, &AtomicBool::new(false), &mut |_, _| {})
    }

    fn library(&self) -> Library {
        self.pack(None).unwrap().library
    }
}
