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

/// From here on, 83 of 100 keys were right in the final exam on dance music, and 76 of 100 on open music of other kinds.
/// Whoever keeps the answers also keeps whether they were sure, so a new number here needs a new [`VERSION`] too.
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
/// `None` also when a number is negative, endless or no number at all. [`notes::of`] never gives those.
pub fn judge(heard: &notes::Heard) -> Option<FoundKey> {
    let notes = heard.notes.as_flattened();
    let usable = notes.iter().all(|x| *x >= 0.0) && notes.iter().sum::<f64>().is_finite();
    if !usable || heard.clear.is_nan() || heard.clear < FEWEST {
        return None;
    }
    let chances = profiles::chances(&heard.notes);
    let (key, chance) = Key::all().zip(chances).max_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(FoundKey { key, sure: sure::of(&heard.notes, key, chance) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use notes::{Heard, Notes};

    #[test]
    fn numbers_that_make_no_sense_give_no_key() {
        let mut good = Notes::default();
        for note in [0, 3, 7] {
            good[3][note] = 1.0;
        }
        let judge = |notes| judge(&Heard { notes, clear: 5.0 });
        assert_eq!(judge(good).map(|found| found.key), Some(Key::new(0, true)));
        for wrong in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, f64::MAX] {
            let mut notes = good;
            notes[2][5] = wrong;
            notes[6][11] = wrong;
            assert_eq!(judge(notes), None, "{wrong}");
        }
        for large in [1e-300, 1e-9, 1e300] {
            let sure = judge(good.map(|octave| octave.map(|x| x * large))).expect("a key").sure;
            assert!((0.0..=1.0).contains(&sure), "{large}: {sure}");
        }
    }
}
