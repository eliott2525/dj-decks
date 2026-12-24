//! Finds the musical key of a track, without AI. The rules are in `../SPEC.md`.
//!
//! 1. [`notes`]: how much of each of the 12 notes is in the track, in each of seven octaves.
//! 2. [`profiles`]: how much of each note a key has. We turn the profile of major and the one of minor to all 12
//!    notes, and take the key that fits best.
#![forbid(unsafe_code)]

/// Public for `examples/sums.rs`, which prepares the numbers for the profiles.
pub mod notes;
mod profiles;
mod sure;

use deck_core::Track;
use library_types::Key;

/// Goes up when an answer can change. Tracks with an older one are listened to again.
pub const VERSION: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoundKey {
    pub key: Key,
    /// How sure it is, from 0 to 1: the chance that this key is right, learned from tracks where people wrote it down.
    /// Below [`SURE`], the owner should check it.
    pub sure: f64,
}

pub const SURE: f64 = 0.7;

/// With fewer clear tones than this in an average piece, there are no notes. Made-up noise and drums have at most 0.03.
/// Of 1159 real tracks, the poorest one has 0.46, and only 5 have less than 1.
const FEWEST: f64 = 0.25;

/// The key of a whole track. `None` when there are no notes in it.
pub fn find(track: &Track) -> Option<FoundKey> {
    if track.decoded() < 2 * u64::from(track.rate()) {
        return None;
    }
    judge(&notes::of(track)?)
}

/// The second half of [`find`]: the key from the notes alone. `examples/exam.rs` uses it on numbers that were kept.
pub fn judge(heard: &notes::Heard) -> Option<FoundKey> {
    if heard.clear < FEWEST {
        return None;
    }
    let chances = profiles::chances(&heard.notes);
    let (key, chance) = Key::all().zip(chances).max_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(FoundKey { key, sure: sure::of(&heard.notes, key, chance) })
}
