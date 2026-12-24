//! How sure we are of a key.
//!
//! The chance from the profiles alone says too little, and it misses the most common mistake: the right note, but major
//! in place of minor or the reverse. So we also look at the third. That is the note which tells the two apart, four
//! semitones above the tonic in major and three in minor.

use crate::notes::Notes;
use library_types::Key;

// `profiles.py` learned these three from the same tracks as the profiles, with chances from profiles that hadn't seen
// the track.
const CHANCE: f64 = 1.10;
const THIRD: f64 = 1.83;
const OFFSET: f64 = -0.40;
/// Part of an average note. An octave with hardly any third in it says nothing.
const FLOOR: f64 = 0.1;

/// The chance that `key` is right, from 0 to 1. `chance` is the one that the profiles give it.
pub fn of(notes: &Notes, key: Key, chance: f64) -> f64 {
    let odds = (chance / (1.0 - chance + 1e-4)).ln();
    1.0 / (1.0 + (-(CHANCE * odds + THIRD * third(notes, key) + OFFSET)).exp())
}

/// How much of the two thirds belongs to this key, and not to the other key on the same note: the mean of all octaves.
fn third(notes: &Notes, key: Key) -> f64 {
    let notes = notes.map(|octave| octave.map(f64::sqrt));
    let floor = FLOOR * notes.iter().flatten().sum::<f64>() / notes.as_flattened().len() as f64;
    let (ours, other) = if key.minor { (3, 4) } else { (4, 3) };
    let part = |octave: &[f64; 12]| {
        let [ours, other] = [ours, other].map(|up| octave[(usize::from(key.tonic) + up) % 12]);
        ours / (ours + other + floor).max(f64::MIN_POSITIVE)
    };
    notes.iter().map(part).sum::<f64>() / notes.len() as f64
}
