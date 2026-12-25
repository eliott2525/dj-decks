//! Random numbers, random libraries and folders for the tests.

use decks_store::{Problem, Ready, corrections};
use decks_types::{
    AudioId, Correction, Damage, Device, Field, Grid, Key, Library, MOST_REPLACED, Playlist, Song, Stamp, What,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

/// Each write as after a new repair, so that an error in one of them doesn't stop the next.
pub fn ready(top: &Path) -> Result<Ready, Problem> {
    Ready::test_folder(top).map_err(|problem| Problem::Stick(problem.0))
}

pub fn publish(top: &Path, library: &Library) -> Result<(), Problem> {
    decks_store::publish(&ready(top)?, library)
}

pub fn add(top: &Path, correction: &Correction) -> Result<(), Problem> {
    corrections::add(&ready(top)?, correction)
}

pub fn clear(top: &Path, device: Device, known: &[Correction]) -> Result<(), Problem> {
    corrections::clear(&ready(top)?, device, known)
}

/// A correction that replaces nothing.
pub fn said(id: AudioId, what: What, count: u64, by: u32) -> Correction {
    Correction { id, what, stamp: Stamp { count, by: Device(by) }, replaces: Vec::new(), decoder: 1 }
}

/// Stamps that a correction could replace, up to the most that are allowed.
pub fn stamps(rng: &mut Rng) -> Vec<Stamp> {
    let many = *rng.pick(&[0, 0, 1, 1, 2, 5, MOST_REPLACED]);
    (0..many).map(|_| Stamp { count: rng.next() >> 20, by: Device(rng.next() as u32) }).collect()
}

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

    /// From 0 up to, but without, 1.
    pub fn part(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn id(&mut self) -> AudioId {
        let mut id = [0; 16];
        id[..8].copy_from_slice(&self.next().to_le_bytes());
        id[8..].copy_from_slice(&self.next().to_be_bytes());
        AudioId(id)
    }
}

/// Seeds for a random test. `OWN_ROUND=1` and so on give other ones, for a long search on GitHub.
pub fn seeds(test: u64, many: u64) -> std::ops::Range<u64> {
    let round: u64 = std::env::var("OWN_ROUND").map_or(0, |round| round.parse().unwrap());
    let first = (round * 1000 + test) * 1000;
    first..first + many
}

/// How often a slow test tries. GitHub's machines (`CI`) take their time, and this computer doesn't.
pub fn rounds(here: u64, on_github: u64) -> u64 {
    if std::env::var_os("CI").is_some() { on_github } else { here }
}

/// A folder on the disk that goes away at the end of the test.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new(name: &str) -> Folder {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("own-{name}-{}-{number}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Folder(path)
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

/// Every file below a folder with its bytes, by its path from there. Folders are there too, without bytes.
pub type Files = BTreeMap<PathBuf, Option<Vec<u8>>>;

pub fn files(top: &Path) -> Files {
    fn walk(top: &Path, folder: &Path, all: &mut Files) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(top).unwrap().to_path_buf();
            if path.is_dir() {
                all.insert(name, None);
                walk(top, &path, all);
            } else {
                all.insert(name, Some(fs::read(&path).unwrap()));
            }
        }
    }
    let mut all = Files::new();
    walk(top, top, &mut all);
    all
}

/// When each file and folder was last changed.
pub fn times(top: &Path) -> BTreeMap<PathBuf, SystemTime> {
    let mut all: BTreeMap<_, _> = files(top)
        .into_keys()
        .map(|name| {
            let time = fs::metadata(top.join(&name)).unwrap().modified().unwrap();
            (name, time)
        })
        .collect();
    all.insert(PathBuf::new(), fs::metadata(top).unwrap().modified().unwrap());
    all
}

/// Makes the folder hold exactly these files.
pub fn put(top: &Path, all: &Files) {
    let _ = fs::remove_dir_all(top);
    fs::create_dir_all(top).unwrap();
    for (name, bytes) in all {
        match bytes {
            None => fs::create_dir_all(top.join(name)).unwrap(),
            Some(bytes) => fs::write(top.join(name), bytes).unwrap(),
        }
    }
}

/// Pieces of names. Each one is invented.
pub const PIECES: &[&str] = &[
    "Zorvane",
    "zor",
    "ZORVANEL",
    "Élodive",
    "elo",
    "E\u{301}lodive",
    "Straßel",
    "strasse",
    "Œuvrane",
    "Ærolith",
    "Møllick",
    "Łodrin",
    "Đurvane",
    "Ilgın",
    "İzmork",
    "Don't",
    "Don’t",
    "Dont",
    "l'Orvette",
    "'n'",
    "'",
    "&",
    "-",
    "(Kelb Remix)",
    "[Dub]",
    "feat.",
    "東京夜",
    "東",
    "さくら",
    "ナミ",
    "漢字mix",
    "Ночь",
    "ночной",
    "Мотор",
    "Ωραία",
    "12",
    "12\"",
    "1999",
    "2",
    "a",
    "A",
    "b",
    "ab",
    "abc",
    "Señal",
    "naïf",
    "Ångrel",
    "Čarnik",
    "%",
    "_",
    "a_b",
    "\\",
    "*",
    "\"",
    "NOT",
    "OR",
    "NEAR",
    "title",
    "🎧",
    "🎧abc",
    "…",
    "Vol.2",
    "x/y",
];

pub fn name(rng: &mut Rng) -> String {
    if rng.chance(8) {
        return String::new();
    }
    let between = if rng.chance(90) { " " } else { *rng.pick(&["", "  ", "-", "\t", "\u{a0}", "/"]) };
    let pieces = [1, 1, 2, 2, 3, 5];
    (0..*rng.pick(&pieces)).map(|_| *rng.pick(PIECES)).collect::<Vec<_>>().join(between)
}

pub fn grid(rng: &mut Rng) -> Grid {
    // Many songs with the same tempo, so that the order needs the other names.
    let bpm = match rng.below(8) {
        0 => 1.0,
        1 => 1000.0,
        2 => 1.0 + rng.part() * 999.0,
        _ => *rng.pick(&[90.0, 120.0, 120.00000000000001, 128.0, 174.5]),
    };
    let first = match rng.below(4) {
        0 => 0.0,
        1 => rng.part() * 1e-9,
        2 => 86_399.999,
        _ => rng.part(),
    };
    Grid { bpm, first, bar: rng.chance(50) }
}

pub fn key(rng: &mut Rng) -> Key {
    Key::new(rng.below(12) as u8, rng.chance(50))
}

pub fn what(rng: &mut Rng) -> What {
    match rng.below(7) {
        0 | 1 => What::Grid(Some(grid(rng))),
        2 => What::Grid(None),
        3 | 4 => What::Key(Some(key(rng))),
        5 => What::Key(None),
        _ => What::Found(*rng.pick(&[Field::Grid, Field::Key])),
    }
}

pub fn library(rng: &mut Rng, number: u64, songs: usize) -> Library {
    let mut library = Library { stick: rng.next().max(1), number, decoder: rng.next() as u32, ..Library::default() };
    for i in 0..songs {
        let copy = if i > 0 && rng.chance(15) { Some(rng.below(i)) } else { None };
        let mut song = Song {
            id: rng.id(),
            place: format!("{}/{i} {}.mp3", rng.pick(&["Music", "Müsik/ナミ", "a'b"]), rng.pick(PIECES)),
            size: *rng.pick(&[0, 1, 5_000_000, u64::MAX]),
            sum: rng.id().0,
            title: name(rng),
            artist: name(rng),
            album: name(rng),
            genre: name(rng),
            seconds: *rng.pick(&[0.0, 0.1, 213.733, 1e6]),
            found_grid: rng.chance(80).then(|| grid(rng)),
            beats_doubt: rng.chance(30),
            bar_doubt: rng.chance(30),
            found_key: rng.chance(80).then(|| key(rng)),
            key_doubt: rng.chance(30),
            damage: Damage { silent: *rng.pick(&[0.0, 0.0, 0.25, 1e4]), cut: rng.chance(10) },
            added: *rng.pick(&[0, 1, 20_000, 20_001, 20_002, u32::MAX]),
        };
        if let Some(copy) = copy {
            let other: &Song = &library.songs[copy];
            (song.title, song.artist, song.album) = (other.title.clone(), other.artist.clone(), other.album.clone());
        }
        library.songs.push(song);
    }
    for _ in 0..rng.below(5) {
        let many = if songs == 0 { 0 } else { *rng.pick(&[0, 1, 2, 30]) };
        let songs = (0..many).map(|_| rng.below(songs) as u32).collect();
        library.playlists.push(Playlist { name: name(rng), songs });
    }
    // One for each song and field, also for a song whose file is gone.
    let mut all = BTreeMap::new();
    for _ in 0..rng.below(songs + 2) {
        let id = if songs == 0 || rng.chance(10) { rng.id() } else { rng.pick(&library.songs).id };
        let (what, count, by) = (what(rng), 1 + rng.next() % 1_000_000, *rng.pick(&[0, 1, 2, 77, u32::MAX]));
        let correction = Correction { replaces: stamps(rng), decoder: rng.next() as u32, ..said(id, what, count, by) };
        all.insert((id, correction.what.field()), correction);
    }
    library.corrections = all.into_values().collect();
    for i in (1..library.corrections.len()).rev() {
        library.corrections.swap(i, rng.below(i + 1));
    }
    library
}
