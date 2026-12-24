//! The library on a USB stick, the corrections of the players, and the search. The player uses this crate too. The rules
//! are in `../SPEC.md`.
//!
//! Reading takes the top folder of the stick. Writing takes a [`Ready`], which only a repair gives.
#![forbid(unsafe_code)]

pub use decks_stick::Ready;

use decks_types::{AudioId, Library};
use std::path::{Path, PathBuf};

/// Why something didn't work. The text is for the owner, in plain English.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// There is no library on this stick.
    Nothing,
    /// There is one, but no complete copy of it is left.
    Damaged(String),
    /// The stick can't be read or written, for example because it is gone or full.
    Stick(String),
}

/// What was on a stick.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    pub library: Library,
    /// A newer copy was damaged or not finished, and this is the one before it. The owner must be told.
    pub older: bool,
}

/// Reads and checks the library. It never writes, and needs no repair.
pub fn read(top: &Path) -> Result<Read, Problem> {
    todo!("{}", top.display())
}

/// Makes the stick hold this library instead of the one before. When it returns `Ok`, it survives a power cut.
pub fn publish(stick: &Ready, library: &Library) -> Result<(), Problem> {
    todo!("{stick:?} {}", library.number)
}

/// What the Mac wants on a stick.
pub struct Load<'a> {
    /// The songs without a `place`, `size` and `sum`, and without `stick` and `number`: [`fill`] finds those out.
    pub library: Library,
    /// The music file of each song on the Mac, in the order of the songs.
    pub files: Vec<PathBuf>,
    /// The bytes of the waveform of a song, when there is one.
    pub wave: &'a dyn Fn(AudioId) -> Option<Vec<u8>>,
    /// Whether this file on the Mac still holds this song. Asked after a copy.
    pub still: &'a dyn Fn(AudioId, &Path) -> bool,
    /// The largest number that the Mac remembers for this stick, or 0.
    pub last: u64,
}

/// What [`fill`] did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Filled {
    /// What is on the stick now, exactly as [`read`] gives it.
    pub library: Library,
    /// Songs that were copied, and the bytes of those.
    pub copied: usize,
    pub bytes: u64,
    /// Songs that were there already.
    pub kept: usize,
    /// Files that no library names any more, and that were taken away.
    pub removed: usize,
    /// Songs that aren't on the stick, and why.
    pub failed: Vec<(AudioId, String)>,
    /// `stop` became true. What is on the stick is complete, but not everything that was asked for.
    pub stopped: bool,
}
