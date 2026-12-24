//! The words that all parts of the music library share. The exact rules are in `../SPEC.md`.
#![forbid(unsafe_code)]

mod correction;
mod key;

pub use correction::{Correction, Device, Field, Heads, MOST_REPLACED, Stamp, What, settle};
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

/// A steady tempo, with the same meaning as `beat_finder::Found`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    /// Beats per minute, from 1 to 1000.
    pub bpm: f64,
    /// The time of a beat in seconds, from 0 to [`Grid::LATEST`].
    pub first: f64,
    /// True when `first` is the first beat of a bar of four. Otherwise nobody knows where the bars begin.
    pub bar: bool,
}

impl Grid {
    /// No song is this long. With far larger numbers, adding one beat would change nothing any more.
    pub const LATEST: f64 = 1e6;

    /// A deck can use it.
    pub fn possible(&self) -> bool {
        (1.0..=1000.0).contains(&self.bpm) && (0.0..=Grid::LATEST).contains(&self.first)
    }
}

/// What the decoder noticed in the file.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Damage {
    /// This many seconds are damaged, and silent now.
    pub silent: f64,
    /// The file stops before its own end.
    pub cut: bool,
}

impl Damage {
    pub fn any(&self) -> bool {
        self.cut || self.silent > 0.0
    }
}

/// One song. It only holds what programs found: what the owner said is in [`Library::corrections`], and nothing ever
/// writes one into the other.
#[derive(Debug, Clone, PartialEq)]
pub struct Song {
    pub id: AudioId,
    /// Where the music is, from the top of the stick, with `/` between folders.
    pub place: String,
    /// The length of that file in bytes, and the first half of its BLAKE3 checksum.
    pub size: u64,
    pub sum: [u8; 16],
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub seconds: f64,
    pub found_grid: Option<Grid>,
    /// The program isn't sure that the beats are right.
    pub beats_doubt: bool,
    /// It isn't sure which beat is the first one of the bar, or doesn't know it.
    pub bar_doubt: bool,
    pub found_key: Option<Key>,
    pub key_doubt: bool,
    pub damage: Damage,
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
    /// The number of this stick, chosen by chance when it got its first library. Never 0 on a stick.
    pub stick: u64,
    /// Goes up by at least one each time that this stick is written. Never 0 on a stick.
    pub number: u64,
    /// The number of the decoder that all found answers belong to.
    pub decoder: u32,
    pub songs: Vec<Song>,
    pub playlists: Vec<Playlist>,
    /// Every correction that the Mac knew when it wrote this, also those that were replaced, and those of songs that
    /// aren't on this stick. With only the newest ones, a player that still has an older one would show a disagreement.
    pub corrections: Vec<Correction>,
}

/// What the player shows and uses for one song.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shown {
    pub grid: Option<Grid>,
    /// Never true when the grid comes from the owner.
    pub beats_doubt: bool,
    pub bar_doubt: bool,
    pub grid_by_owner: bool,
    /// The grid comes from the owner, but it was made with another decoder, so the sound can start at another moment.
    pub grid_other_decoder: bool,
    /// Two devices said different things about the grid. `grid` is the one that counts, until the owner chooses.
    pub grid_disagrees: bool,
    pub key: Option<Key>,
    pub key_doubt: bool,
    pub key_by_owner: bool,
    pub key_disagrees: bool,
}

impl Shown {
    /// The owner should look at this song.
    pub fn needs_a_look(&self) -> bool {
        self.beats_doubt || self.bar_doubt || self.grid_other_decoder || self.grid_disagrees || self.key_disagrees
    }
}

impl Library {
    /// What to show for each song, in the order of [`Library::songs`]. `newer` are corrections that aren't in the
    /// library yet, because a player made them after the Mac wrote the stick.
    pub fn shown(&self, newer: &[Correction]) -> Vec<Shown> {
        let settled = settle(self.corrections.iter().chain(newer));
        self.songs.iter().map(|song| song.shown(|field| settled.get(&(song.id, field)), self.decoder)).collect()
    }
}

impl Song {
    /// What to show, when `said` gives what the owner said about a field of this song. `decoder` is the number of ours.
    pub fn shown<'a>(&self, said: impl Fn(Field) -> Option<&'a Heads>, decoder: u32) -> Shown {
        let mut shown = Shown {
            grid: self.found_grid,
            beats_doubt: self.beats_doubt,
            bar_doubt: self.bar_doubt,
            key: self.found_key,
            key_doubt: self.key_doubt,
            ..Shown::default()
        };
        if let Some(heads) = said(Field::Grid) {
            shown.grid_disagrees = heads.disagree();
            if let What::Grid(grid) = heads.first().what {
                shown.grid = grid;
                (shown.beats_doubt, shown.bar_doubt, shown.grid_by_owner) = (false, false, true);
                shown.grid_other_decoder = grid.is_some() && heads.first().decoder != decoder;
            }
        }
        if let Some(heads) = said(Field::Key) {
            shown.key_disagrees = heads.disagree();
            if let What::Key(key) = heads.first().what {
                (shown.key, shown.key_doubt, shown.key_by_owner) = (key, false, true);
            }
        }
        shown
    }
}
