//! The words that all library prototypes share. The exact rules are in `../SPEC.md`.
#![forbid(unsafe_code)]

mod correction;
mod key;

pub use correction::{Correction, Device, Field, What, next_count, settle};
pub use key::Key;

use std::fmt;

/// Who a track is. It is calculated from the packed sound inside the file, so a new name, a new folder or new tags give
/// the same one. Another format, or another encoder, gives another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AudioId(pub [u8; 16]);

impl fmt::Display for AudioId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl AudioId {
    /// Reads what [`AudioId`] prints: 32 signs, small letters.
    pub fn parse(text: &str) -> Option<AudioId> {
        let ok = text.len() == 32 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        let mut id = [0; 16];
        for (i, byte) in id.iter_mut().enumerate() {
            *byte = u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()?;
        }
        ok.then_some(AudioId(id))
    }
}

/// A steady tempo, with the same meaning as `beat_finder::Found` and as the beats file of the test window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    /// Beats per minute, from 1 to 1000.
    pub bpm: f64,
    /// The time of a beat in seconds, 0 or more.
    pub first: f64,
    /// True when `first` is the first beat of a bar of four.
    pub bar: bool,
}

/// One song. It only holds what programs found: what the owner said is in [`Library::corrections`], and nothing ever
/// writes one into the other.
#[derive(Debug, Clone, PartialEq)]
pub struct Song {
    pub id: AudioId,
    /// Where the file is, from the top of the stick, with `/` between folders.
    pub place: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub seconds: f64,
    pub found_grid: Option<Grid>,
    /// The program isn't sure about the beats, or about the first beat of the bar.
    pub grid_doubt: bool,
    pub found_key: Option<Key>,
    pub key_doubt: bool,
    /// The day it was added: days since 1 January 1970.
    pub added: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playlist {
    pub name: String,
    /// Places in [`Library::songs`], in the order of the owner. A song can be there twice.
    pub songs: Vec<u32>,
}

/// Everything that the Mac puts on a stick, without the music and the waveforms.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Library {
    /// Goes up by at least one each time the Mac writes this stick. Never 0 on a stick.
    pub number: u64,
    pub songs: Vec<Song>,
    pub playlists: Vec<Playlist>,
    /// All corrections that the Mac knew when it wrote this. One for each song and field: see [`settle`].
    pub corrections: Vec<Correction>,
}

/// What the player shows and uses for one song.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    pub grid: Option<Grid>,
    /// Never true when the grid comes from the owner.
    pub grid_doubt: bool,
    pub grid_by_owner: bool,
    pub key: Option<Key>,
    pub key_doubt: bool,
    pub key_by_owner: bool,
}

impl Library {
    /// What to show for each song, in the order of [`Library::songs`]. `newer` are corrections that aren't in the
    /// library yet, because a player made them after the Mac wrote the stick.
    pub fn shown(&self, newer: &[Correction]) -> Vec<Shown> {
        let settled = settle(self.corrections.iter().chain(newer).copied());
        let said = |song: &Song, field| settled.get(&(song.id, field)).map(|c| c.what);
        let show = |song: &Song| {
            let mut shown = Shown {
                grid: song.found_grid,
                grid_doubt: song.grid_doubt,
                grid_by_owner: false,
                key: song.found_key,
                key_doubt: song.key_doubt,
                key_by_owner: false,
            };
            if let Some(What::Grid(grid)) = said(song, Field::Grid) {
                (shown.grid, shown.grid_doubt, shown.grid_by_owner) = (grid, false, true);
            }
            if let Some(What::Key(key)) = said(song, Field::Key) {
                (shown.key, shown.key_doubt, shown.key_by_owner) = (key, false, true);
            }
            shown
        };
        self.songs.iter().map(show).collect()
    }
}
