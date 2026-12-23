//! Finds the musical key of a track, without AI. The rules are in `../SPEC.md`.
#![forbid(unsafe_code)]

use deck_core::Track;
use library_types::Key;

/// Goes up when an answer can change. Tracks with an older one are listened to again.
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoundKey {
    pub key: Key,
    /// How sure it is, from 0 to 1. Below [`SURE`], the owner should check it.
    pub sure: f64,
}

pub const SURE: f64 = 0.5;

/// The key of a whole track. `None` when there are no notes in it.
pub fn find(track: &Track) -> Option<FoundKey> {
    let _ = track;
    unimplemented!()
}
