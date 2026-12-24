//! A stick that our Mac app wrote. It is only read (rule F4). What a player or the owner corrected counts more than what
//! was found.

use crate::folder::tidy;
use crate::visit::Visit;
use deck_catalogue::{Catalogue, Playlist, Song};
use deck_core::Beats;
use decks_types::{AudioId, Shown};
use decks_wave::Wave;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

/// What the library says about the file of a song.
#[derive(Clone)]
pub struct Known {
    id: AudioId,
    size: u64,
    sum: [u8; 16],
    shown: Shown,
}

pub fn read(visit: &Visit) -> Result<(), String> {
    let library = decks_store::read(&visit.top).map_err(|problem| problem.to_string())?.library;
    // Without the corrections, the music can still be played.
    let newer = decks_store::corrections::read(&visit.top).unwrap_or_else(|problem| {
        eprintln!("the corrections on the stick can't be read: {problem}");
        Default::default()
    });
    let shown = library.shown(&newer.all);
    let files = library.songs.iter().zip(&shown).map(|(song, shown)| {
        let known = Known { id: song.id, size: song.size, sum: song.sum, shown: *shown };
        (decks_store::music(&visit.top, song), Some(known))
    });
    let files = files.collect();
    let songs = library.songs.into_iter().zip(shown).map(|(song, shown)| Song {
        title: Some(tidy(&song.title)).filter(|title| !title.is_empty()).unwrap_or_else(|| file_name(&song.place)),
        artist: tidy(&song.artist),
        album: tidy(&song.album),
        genre: tidy(&song.genre),
        seconds: song.seconds,
        bpm: shown.grid.map(|grid| grid.bpm),
        key: shown.key,
        added: Some(song.added),
    });
    let playlists = library.playlists.into_iter().map(|list| Playlist { name: tidy(&list.name), songs: list.songs });
    visit.songs(Catalogue::new(songs.collect(), playlists.collect()), files, true);
    Ok(())
}

/// Without the number that our Mac app puts at the end.
fn file_name(place: &str) -> String {
    let name = tidy(&Path::new(place).file_stem().unwrap_or_default().to_string_lossy());
    match name.rsplit_once(" [") {
        Some((name, _)) if !name.is_empty() => name.into(),
        _ if name.is_empty() => "Song".into(),
        _ => name,
    }
}

pub fn wave(top: &Path, known: &Known) -> Option<Wave> {
    Wave::from_bytes(&decks_store::wave(top, known.id).ok()??).ok().filter(|wave| wave.rate > 0)
}

/// Beats for the deck.
pub struct Found {
    pub bpm: f64,
    pub beats: Arc<Beats>,
    pub first: Option<u32>,
}

impl Found {
    /// `at` is the time of a beat, and of the first one of a bar when `bar` is true.
    pub fn new(bpm: f64, at: f64, bar: bool, rate: u32, frames: u64) -> Option<Found> {
        let beats = Beats::steady(bpm, at, rate, frames);
        let start = *beats.places().first()?;
        // With fewer than two beats, nobody knows how long one is.
        beats.places().get(1)?;
        let number = (at * f64::from(rate) - start) / (60.0 / bpm * f64::from(rate));
        let first = bar.then(|| number.round().rem_euclid(4.0) as u32);
        Some(Found { bpm, beats: Arc::new(beats), first })
    }
}

impl Known {
    pub fn beats(&self, rate: u32, frames: u64) -> Option<Found> {
        let grid = self.shown.grid.filter(|grid| grid.possible())?;
        Found::new(grid.bpm, grid.first, grid.bar, rate, frames)
    }

    /// Nobody has looked for the beats of this song yet. The Mac always has a doubt when it looked and found nothing. The
    /// owner can also have said that there are none.
    pub fn nobody_looked(&self) -> bool {
        let Shown { grid, beats_doubt, grid_by_owner, grid_disagrees, .. } = self.shown;
        grid.is_none() && !beats_doubt && !grid_by_owner && !grid_disagrees
    }

    /// The file has the right length. It says nothing about what is in it, and takes no time.
    pub fn may_be(&self, file: &Path) -> bool {
        std::fs::metadata(file).is_ok_and(|about| about.len() == self.size)
    }

    /// The file is the one that was analysed (rule D7). It reads all of it, and stops when `go_on` says no.
    pub fn is(&self, file: &Path, go_on: impl Fn() -> bool) -> bool {
        let sum = || {
            let mut file = File::open(file)?;
            let (mut sum, mut piece, mut length) = (blake3::Hasher::new(), vec![0; 1 << 20], 0);
            loop {
                match file.read(&mut piece)? {
                    0 => return Ok((length, sum.finalize())),
                    _ if !go_on() => return Err(std::io::ErrorKind::Interrupted.into()),
                    more => {
                        sum.update(piece.get(..more).unwrap_or_default());
                        length += more as u64;
                    }
                }
            }
        };
        let sum: std::io::Result<_> = sum();
        sum.is_ok_and(|(length, sum)| length == self.size && sum.as_bytes().starts_with(&self.sum))
    }
}
