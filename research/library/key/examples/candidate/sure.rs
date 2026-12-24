//! How sure the candidate is of a key.
//!
//! The chance from the profiles alone says too little, and it misses the most common mistake: the right note, but major
//! in place of minor or the reverse. So we also look at the third. That is the note which tells the two apart, four
//! semitones above the tonic in major and three in minor.

use super::profiles::nearer;
use library_key::notes::Notes;
use library_types::Key;

// `profiles.py` learned these three from the same tracks as the profiles, with chances from profiles that hadn't seen
// the track. The source and its licence are in `../../SOURCES.md`.
const CHANCE: f64 = 1.12;
const THIRD: f64 = 1.56;
const OFFSET: f64 = -0.32;

/// The chance that `key` is right, from 0 to 1. `chance` is the one that the profiles give it.
pub fn of(notes: &Notes, key: Key, chance: f64) -> f64 {
    let odds = (chance / (1.0 - chance + 1e-4)).ln();
    1.0 / (1.0 + (-(CHANCE * odds + THIRD * third(notes, key) + OFFSET)).exp())
}

/// How much of the two thirds belongs to this key, and not to the other key on the same note. One average note is added
/// below, so that it is near 0 when there is hardly any third.
fn third(notes: &Notes, key: Key) -> f64 {
    let notes = nearer(notes);
    let average = notes.iter().flatten().sum::<f64>() / notes.as_flattened().len() as f64;
    let (ours, other) = if key.minor { (3, 4) } else { (4, 3) };
    // All octaves together. An octave alone could be nearly silent, and would still have one full voice of seven.
    let [ours, other] =
        [ours, other].map(|up| notes.iter().map(|octave| octave[(usize::from(key.tonic) + up) % 12]).sum::<f64>());
    ours / (ours + other + average).max(f64::MIN_POSITIVE)
}
