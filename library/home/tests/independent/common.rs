//! Random numbers, small music files and an analyser that writes down what it did.

use deck_core::{SILENCE, Track};
use decks_analyse::{Analyser, Answer};
use decks_home::{Home, Problem, Report, Scan};
use decks_types::{AudioId, Grid, Key, Library};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Random numbers that are the same each time (SplitMix64).
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// From 0 up to, but without, `end`.
    pub fn below(&mut self, end: usize) -> usize {
        (self.next() % end.max(1) as u64) as usize
    }

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub fn pick<'a, T>(&mut self, all: &'a [T]) -> &'a T {
        &all[self.below(all.len())]
    }
}

/// Seeds for a random test. `OWN_ROUND=1` and so on give other ones, and `KILLS=10` ten times as many, for a long search
/// on GitHub.
pub fn seeds(test: u64, many: u64) -> std::ops::Range<u64> {
    let round: u64 = std::env::var("OWN_ROUND").map_or(0, |round| round.parse().unwrap());
    let first = (round * 1000 + test) * 1000;
    let times: u64 = std::env::var("KILLS").map_or(1, |times| times.parse().unwrap());
    first..first + many * times
}

/// A folder on the disk that goes away at the end of the test.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new(name: &str) -> Folder {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("own-{name}-{}-{number}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("music")).unwrap();
        Folder(path)
    }

    pub fn music(&self) -> PathBuf {
        self.0.join("music")
    }

    pub fn master(&self) -> Home {
        Home::open(&self.0.join("master")).unwrap()
    }
}

impl std::ops::Deref for Folder {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

pub fn chunk(name: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
    let mut all = name.to_vec();
    all.extend((bytes.len() as u32).to_le_bytes());
    all.extend(bytes);
    if bytes.len() % 2 == 1 {
        all.push(0);
    }
    all
}

/// Title, artist, album and genre in the way of WAV files.
pub fn info(names: [&str; 4]) -> Vec<u8> {
    let mut all = b"INFO".to_vec();
    for (name, text) in [b"INAM", b"IART", b"IPRD", b"IGNR"].into_iter().zip(names) {
        all.extend(chunk(name, &[text.as_bytes(), &[0]].concat()));
    }
    chunk(b"LIST", &all)
}

/// 16 bits, stereo. `before` and `after` are other chunks around the sound.
pub fn wav(rate: u32, samples: &[i16], before: &[u8], after: &[u8]) -> Vec<u8> {
    let mut format = vec![1, 0, 2, 0];
    format.extend(rate.to_le_bytes());
    format.extend((rate * 4).to_le_bytes());
    format.extend([4, 0, 16, 0]);
    let sound: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let inside = [b"WAVE".to_vec(), chunk(b"fmt ", &format), before.to_vec(), chunk(b"data", &sound), after.to_vec()];
    chunk(b"RIFF", &inside.concat())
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

type Act<'a> = Box<dyn Fn(i16, u32) -> Result<Answer, String> + Sync + 'a>;

/// Answers with what `act` says for the number of the song and the version, and counts.
pub struct Fake<'a> {
    pub name: &'static str,
    pub version: u32,
    pub runs: Mutex<Vec<i16>>,
    act: Act<'a>,
}

impl<'a> Fake<'a> {
    pub fn new(name: &'static str, version: u32, act: impl Fn(i16, u32) -> Result<Answer, String> + Sync + 'a) -> Self {
        Fake { name, version, runs: Mutex::new(vec![]), act: Box::new(act) }
    }

    /// An analyser that always works.
    pub fn good(name: &'static str, version: u32) -> Self {
        Fake::new(name, version, move |song, version| Ok(answer(name, song, version, 0)))
    }

    /// The songs it ran for since the last time, sorted.
    pub fn ran(&self) -> Vec<i16> {
        let mut runs = std::mem::take(&mut *self.runs.lock().unwrap());
        runs.sort();
        runs
    }
}

impl Analyser for Fake<'_> {
    fn name(&self) -> &str {
        self.name
    }

    fn version(&self) -> u32 {
        self.version
    }

    fn run(&self, track: &Track, _: &AtomicBool) -> Result<Option<Answer>, String> {
        let song = which(track);
        self.runs.lock().unwrap().push(song);
        (self.act)(song, self.version).map(Some)
    }
}

/// Another answer for each song, version and `salt`.
pub fn answer(name: &str, song: i16, version: u32, salt: u32) -> Answer {
    let number = song as u32 * 7 + version * 3 + salt * 5;
    match name {
        "beats" => Answer::Grid {
            grid: (!number.is_multiple_of(11)).then(|| grid(number)),
            beats_doubt: number.is_multiple_of(2),
            bar_doubt: number.is_multiple_of(5),
        },
        "key" if number.is_multiple_of(11) => Answer::Key { key: None, doubt: number.is_multiple_of(2) },
        "key" => {
            Answer::Key { key: Some(Key::new((number % 12) as u8, number % 5 < 2)), doubt: number.is_multiple_of(2) }
        }
        _ => Answer::Wave(number.to_le_bytes().to_vec()),
    }
}

pub fn grid(number: u32) -> Grid {
    Grid { bpm: 60.0 + f64::from(number % 900) + 0.1, first: f64::from(number) / 7e6, bar: number.is_multiple_of(3) }
}

pub fn prepare(master: &mut Home, all: &[&Fake], threads: usize) -> Report {
    let all: Vec<&dyn Analyser> = all.iter().map(|one| *one as &dyn Analyser).collect();
    master.prepare(&all, threads, &AtomicBool::new(false), &mut |_, _, _| {}).unwrap()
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

pub fn sorted<T: Ord>(all: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut all: Vec<T> = all.into_iter().collect();
    all.sort();
    all
}

/// Writes songs 1 up to `many`, and gives who they are.
pub fn write_songs(folder: &Folder, many: i16) -> Vec<AudioId> {
    let write = |number| {
        let file = folder.music().join(format!("{number}.wav"));
        fs::write(&file, song(number)).unwrap();
        decks_analyse::identify(&file).unwrap().id
    };
    (1..=many).map(write).collect()
}
