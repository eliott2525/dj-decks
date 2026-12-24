//! Keeps the library on a USB stick, and searches it. The rules are in `../SPEC.md`.
#![forbid(unsafe_code)]

mod bytes;
mod copies;
pub mod corrections;
mod disk;
mod fold;
pub mod made_up;
pub mod search;
mod shelves;
mod tables;

pub use fold::words;
pub use search::searches;
pub use shelves::shelves;

use library_types::{Key, Library};
use std::path::Path;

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

/// One way to keep a library on a stick.
pub trait Shelf: Sync {
    fn name(&self) -> &'static str;

    /// Makes the stick hold this library instead of the one before. `stick` is the top folder of the stick. When it
    /// returns `Ok`, the library survives a power cut.
    fn publish(&self, stick: &Path, library: &Library) -> Result<(), Problem>;

    /// Reads and checks everything. It never writes.
    fn read(&self, stick: &Path) -> Result<Read, Problem>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Artist,
    Title,
    /// From slow to fast. Songs without a tempo come last.
    Bpm,
    /// From the newest to the oldest.
    Added,
}

/// What the owner is looking for. Everything must fit.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Ask {
    pub words: String,
    /// The slowest and the fastest tempo, both included.
    pub bpm: Option<(f64, f64)>,
    pub goes_with: Option<Key>,
    pub sort: Sort,
    /// How many songs to skip, and how many to give at most.
    pub skip: usize,
    pub limit: usize,
}

/// The answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hits {
    /// Places in [`Library::songs`].
    pub songs: Vec<u32>,
    /// How many songs fit, without `skip` and `limit`.
    pub total: usize,
}

/// One way to search.
pub trait Search {
    fn name(&self) -> &'static str;
    fn find(&self, ask: &Ask) -> Result<Hits, Problem>;
}
