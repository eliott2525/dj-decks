//! A Mac with songs, a stick, and what a player remembers. The library, the notebook and the writing of the stick are the
//! real ones. Only the analysis of the beats is pretended, because it takes long and has its own tests.

use crate::songs::{self, Song};
use decks_analyse::{Analyser, Answer};
use decks_home::Home;
use decks_store::{Notebook, Ready, corrections};
use decks_sync::{Wish, write_stick};
use decks_types::{AudioId, Correction, Grid, Library, What};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// A folder of our own that goes away at the end.
#[derive(Debug)]
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Folder {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("decks-endurance-{name}-{}-{next}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }

    pub fn make(&self, name: &str) -> PathBuf {
        let folder = self.0.join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Knows the beats of each song from its rate and its length.
struct KnownBeats(HashMap<(u32, u64), Grid>);

impl Analyser for KnownBeats {
    fn name(&self) -> &str {
        "beats"
    }

    fn version(&self) -> u32 {
        1
    }

    fn run(&self, track: &deck_core::Track, _: &AtomicBool) -> Result<Option<Answer>, String> {
        let known = track.len().and_then(|len| self.0.get(&(track.rate(), len)));
        let grid = Some(*known.ok_or("this isn't one of the songs")?);
        Ok(Some(Answer::Grid { grid, beats_doubt: false, bar_doubt: false }))
    }
}

pub struct Mac {
    home: Home,
    pub songs: Vec<Song>,
    /// Who each song is, in the same order.
    pub ids: Vec<AudioId>,
}

impl Mac {
    /// Makes the songs, looks at them, and analyses them.
    pub fn new(folder: &Folder, seed: u64, longest: f64) -> Mac {
        let music = folder.make("music");
        let songs = songs::make(&music, seed, longest);
        let mut home = Home::open(&folder.0.join("library")).unwrap();
        let stop = AtomicBool::new(false);
        home.scan(&music, true, &stop, &mut |_, _| {}).unwrap();
        let beats = KnownBeats(songs.iter().map(|song| ((song.sound.rate(), song.frames()), song.grid)).collect());
        let wave = decks_analyse::wave();
        let report = home.prepare(&[&beats, &*wave], 2, &stop, &mut |_, _, _| {}).unwrap();
        assert!(report.failed.is_empty() && report.damaged.is_empty() && report.not_now.is_empty(), "{report:?}");
        let entries = home.entries().unwrap();
        let name = |file: &Path| file.file_name().map(ToOwned::to_owned);
        let id = |song: &Song| {
            let same = |file: &PathBuf| name(file) == name(&song.file);
            entries.iter().find(|entry| entry.files.iter().any(same)).expect("a song isn't in the library").song.id
        };
        let ids = songs.iter().map(id).collect();
        Mac { home, songs, ids }
    }

    /// Takes the corrections from the stick and writes it again, as the command `decks-library write` does.
    pub fn write(&mut self, stick: Ready) -> Result<(), String> {
        let wrote = write_stick(&mut self.home, stick, &Wish::default(), &AtomicBool::new(false), &mut |_| {});
        let wrote = wrote.map_err(|problem| problem.0)?;
        if !wrote.all_there || !wrote.filled.failed.is_empty() || wrote.took.lost > 0 || wrote.took.damaged {
            return Err(format!("the Mac didn't write all of the stick: {wrote:?}"));
        }
        Ok(())
    }
}

/// A stick that can be pulled out: then its whole folder is gone. A program that has a file of it open can still read that
/// file, which a real stick doesn't allow. `decks-torture playing` does it with a disk that really gives errors.
#[derive(Debug)]
pub struct Stick {
    slot: PathBuf,
    pocket: PathBuf,
}

impl Stick {
    pub fn new(folder: &Folder) -> Stick {
        let slot = folder.make("stick");
        Stick { slot, pocket: folder.0.join("pocket") }
    }

    /// Where the player finds it when it is in.
    pub fn top(&self) -> &Path {
        &self.slot
    }

    pub fn is_in(&self) -> bool {
        self.slot.exists()
    }

    pub fn pull(&self) {
        fs::rename(&self.slot, &self.pocket).unwrap();
    }

    pub fn plug(&self) {
        fs::rename(&self.pocket, &self.slot).unwrap();
    }

    /// Where it is while it is out of the player.
    pub fn pocket(&self) -> &Path {
        &self.pocket
    }
}

/// What a player knows: what is on the stick, and which corrections it made itself.
pub struct Reader {
    pub library: Library,
    pub newer: Vec<Correction>,
}

impl Reader {
    /// Reads a stick, as a player does when one is put in.
    pub fn new(top: &Path) -> Result<Reader, String> {
        let read = decks_store::read(top).map_err(|problem| problem.to_string())?;
        let notes = corrections::read(top).map_err(|problem| problem.to_string())?;
        if read.older || notes.damaged > 0 {
            return Err(format!("the stick is damaged: older {}, {} corrections lost", read.older, notes.damaged));
        }
        Ok(Reader { library: read.library, newer: notes.all })
    }

    /// The grid that counts for this song, and where its music is.
    pub fn song(&self, id: AudioId) -> Result<(&decks_types::Song, decks_types::Shown), String> {
        let at = self.library.songs.iter().position(|song| song.id == id).ok_or("a song isn't on the stick")?;
        Ok((&self.library.songs[at], self.library.shown(&self.newer)[at]))
    }
}

/// Writes a correction from the player on the stick.
pub fn correct(book: &mut Notebook, stick: &Ready, id: AudioId, grid: Grid) -> Result<Correction, String> {
    let reader = Reader::new(stick.top())?;
    book.correct(stick, &reader.library, &reader.newer, id, What::Grid(Some(grid)), reader.library.decoder)
        .map_err(|problem| problem.to_string())
}
