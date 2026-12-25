//! Calculated music, a stick as our Mac app writes it, and a way to wait for what the shelf tells.
#![allow(dead_code)]

use deck_catalogue::{Catalogue, News, Source};
use deck_shelf::{Opened, Place, Shelf, Step, Ticket, Told};
use decks_store::{Load, Ready};
use decks_types::{AudioId, Damage, Grid, Key, Library, Playlist, Song};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

pub const RATE: u32 = 44_100;

/// A folder that goes away with the test.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Folder {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("deck-shelf-{}-{number}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Folder(folder.canonicalize().unwrap())
    }

    pub fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A WAV with a kick on each beat. `first` is the time of the first one.
pub fn wav(seconds: f64, bpm: f64, first: f64, rate: u32) -> Vec<u8> {
    let frames = (seconds * f64::from(rate)) as u32;
    let mut noise = 1_u32;
    let sound = (0..frames).flat_map(|n| {
        let time = f64::from(n) / f64::from(rate) - first;
        let since = time.rem_euclid(60.0 / bpm);
        let kick = if time < 0.0 { 0.0 } else { (-since * 30.0).exp() * (since * 55.0 * std::f64::consts::TAU).sin() };
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let hiss = f64::from(noise >> 16) / 65_536.0 - 0.5;
        let hat = if time < 0.0 { 0.0 } else { (-(time.rem_euclid(30.0 / bpm)) * 200.0).exp() * hiss };
        let one = ((0.7 * kick + 0.2 * hat) * 32_000.0) as i16;
        [one, one].into_iter().flat_map(i16::to_le_bytes)
    });
    let sound: Vec<u8> = sound.collect();
    let mut file = Vec::new();
    file.extend(b"RIFF");
    file.extend((36 + sound.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(2_u16.to_le_bytes());
    file.extend(rate.to_le_bytes());
    file.extend((4 * rate).to_le_bytes());
    file.extend(4_u16.to_le_bytes());
    file.extend(16_u16.to_le_bytes());
    file.extend(b"data");
    file.extend((sound.len() as u32).to_le_bytes());
    file.extend(sound);
    file
}

/// Song `n` has a tempo of `120 + n`, and its first beat is the first of a bar.
pub fn song(n: u8) -> Song {
    Song {
        id: AudioId([n + 1; 16]),
        place: String::new(),
        size: 0,
        sum: [0; 16],
        title: format!("Song {n}"),
        artist: "The Tests".into(),
        album: String::new(),
        genre: String::new(),
        seconds: 40.0,
        found_grid: Some(Grid { bpm: 120.0 + f64::from(n), first: 1.25, bar: true }),
        beats_doubt: false,
        bar_doubt: false,
        found_key: Key::parse("8A"),
        key_doubt: false,
        damage: Damage::default(),
        added: 20_000,
    }
}

/// Writes these songs on a stick, each with 40 seconds of music and its waveform.
pub fn stick(top: &Path, songs: Vec<Song>) -> Library {
    std::fs::create_dir_all(top).unwrap();
    let mac = Folder::new();
    let files: Vec<PathBuf> = (0..songs.len()).map(|n| mac.at(&format!("{n}.wav"))).collect();
    for (song, file) in songs.iter().zip(&files) {
        std::fs::write(file, wav(40.0, 120.0 + f64::from(song.id.0[0] - 1), 1.25, RATE)).unwrap();
    }
    let wave = |id: AudioId| {
        let at = songs.iter().position(|song| song.id == id)?;
        let track = deck_decode::open(&files[at]).ok()?.wait().0;
        Some(decks_wave::draw(&track).to_bytes())
    };
    let lists = vec![Playlist { name: "All".into(), songs: (0..songs.len() as u32).rev().collect() }];
    let load = Load {
        library: Library { decoder: 1, songs: songs.clone(), playlists: lists, ..Library::default() },
        files: files.clone(),
        wave: &wave,
        still: &|_, _| true,
        last: 0,
    };
    let ready = Ready::test_folder(top).unwrap();
    decks_store::fill(&ready, &load, &AtomicBool::new(false), &mut |_| {}).unwrap().library
}

/// The shelf, and everything that it told so far.
pub struct Heard {
    pub shelf: Shelf,
    woken: Receiver<()>,
    pub all: Vec<Told>,
    /// Up to here, `wait` has looked.
    seen: usize,
}

impl Heard {
    pub fn new(place: Option<Place>) -> Heard {
        let (wake, woken) = channel();
        let wake = std::sync::Mutex::new(wake);
        let shelf = Shelf::new(place, move || {
            let _ = wake.lock().unwrap().send(());
        });
        Heard { shelf, woken, all: Vec::new(), seen: 0 }
    }

    /// Waits for the next thing that `wanted` takes. What comes before it is passed over.
    pub fn wait<T>(&mut self, what: &str, mut wanted: impl FnMut(&Told) -> Option<T>) -> T {
        let begun = Instant::now();
        loop {
            while let Some(told) = self.all.get(self.seen) {
                self.seen += 1;
                if let Some(found) = wanted(told) {
                    return found;
                }
            }
            assert!(begun.elapsed() < Duration::from_secs(30), "waited too long for {what}");
            let _ = self.woken.recv_timeout(Duration::from_secs(1));
            self.all.extend(self.shelf.told());
        }
    }

    pub fn source(&mut self, what: &str, wanted: impl Fn(&Source) -> bool) -> Source {
        self.wait(what, |told| match told {
            Told::News(News::Source(source)) if wanted(source) => Some(source.clone()),
            _ => None,
        })
    }

    pub fn ready(&mut self) {
        self.source("ready", |source| matches!(source, Source::Ready { .. }));
    }

    pub fn songs(&mut self) -> Arc<Catalogue> {
        self.wait("songs", |told| match told {
            Told::News(News::Songs(songs)) if !songs.songs().is_empty() => Some(songs.clone()),
            _ => None,
        })
    }

    pub fn step<T>(&mut self, what: &str, ticket: Ticket, wanted: impl Fn(&Step) -> Option<T>) -> T {
        self.wait(what, |told| match told {
            Told::Load { ticket: own, step } if *own == ticket => wanted(step),
            _ => None,
        })
    }

    pub fn opened(&mut self, ticket: Ticket) -> Opened {
        self.step("open", ticket, |step| match step {
            Step::Open(opened) => Some(opened.clone()),
            Step::Refused { why } => panic!("refused: {why}"),
            _ => None,
        })
    }

    pub fn refused(&mut self, ticket: Ticket) -> String {
        self.step("refused", ticket, |step| match step {
            Step::Refused { why } => Some(why.clone()),
            Step::Open(_) => panic!("it was opened"),
            _ => None,
        })
    }

    /// Until nothing is being read any more.
    pub fn quiet(&mut self) {
        let begun = Instant::now();
        while !self.shelf.quiet() {
            assert!(begun.elapsed() < Duration::from_secs(30), "never quiet");
            self.all.extend(self.shelf.told());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn steps(&self, ticket: Ticket) -> Vec<&Step> {
        let own = |told: &'_ &Told| matches!(told, Told::Load { ticket: own, .. } if *own == ticket);
        self.all
            .iter()
            .filter(own)
            .filter_map(|told| if let Told::Load { step, .. } = told { Some(step) } else { None })
            .collect()
    }
}

pub fn pipe(path: &Path) {
    assert!(std::process::Command::new("mkfifo").arg(path).status().unwrap().success());
}
