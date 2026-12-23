//! Draws the waveform of a track. The rules are in `../SPEC.md`.
#![forbid(unsafe_code)]

use deck_core::Track;

/// Goes up when a drawing can change.
pub const VERSION: u32 = 1;

/// Columns for each second of music. It divides 44,100, 48,000, 88,200, 96,000 and 192,000.
pub const PER_SECOND: u32 = 150;

/// What is drawn at one place. 255 is full volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Column {
    /// The loudest number, left or right.
    pub peak: u8,
    /// The loudest number of the low, middle and high sounds.
    pub low: u8,
    pub mid: u8,
    pub high: u8,
}

/// The whole drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wave {
    pub rate: u32,
    /// The length of the track, in frames.
    pub frames: u64,
    pub columns: Vec<Column>,
}

/// These bytes aren't a waveform, or something in them has changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Damaged;

/// Draws a finished track.
pub fn draw(track: &Track) -> Wave {
    let _ = track;
    unimplemented!()
}

impl Wave {
    /// The whole track in this many columns, for the small drawing. Fewer when the track has fewer columns.
    pub fn overview(&self, width: usize) -> Vec<Column> {
        let _ = width;
        unimplemented!()
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        unimplemented!()
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Wave, Damaged> {
        let _ = bytes;
        unimplemented!()
    }
}
