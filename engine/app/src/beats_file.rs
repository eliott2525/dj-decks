//! The small text file next to a track, that says where its beats are.
//!
//! ```text
//! bpm 124.5
//! first 0.35
//! ```

use std::path::{Path, PathBuf};

/// A steady tempo: how fast, and the time of the first beat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeatsFile {
    /// Beats per minute, from 1 to 1000.
    pub bpm: f64,
    /// Where any beat is, in seconds from the start of the track. Finite, and never below 0.
    pub first: f64,
}

/// Where the file of a track is: in the same folder, with the same name and `.beats.txt` instead of the extension.
/// `Song.mp3` has `Song.beats.txt`.
pub fn path_for(track: &Path) -> PathBuf {
    todo!()
}

/// Reads what the owner wrote. People write these by hand, so it accepts lines in any order, empty lines, comments
/// after `#`, capital letters, spaces anywhere around a word, `:` or `=` between the name and the number, a comma instead
/// of the point, and the line ends of any computer. A name that comes twice or that we don't know, a missing line and a
/// number out of its limits are errors. The error says which line and what to write instead, in plain English.
pub fn parse(text: &str) -> Result<BeatsFile, String> {
    todo!()
}

/// The text of the file. [`parse`] gives back exactly the same numbers.
pub fn write(beats: &BeatsFile) -> String {
    todo!()
}
