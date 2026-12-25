//! Version 2, an experiment of 24 December 2026. The library doesn't use it: it doesn't find more right keys than
//! [`library_key::find`]. The numbers are in `research/library/notes/02-key.md`.
//!
//! It starts from the same 84 numbers. Two things differ: a logarithm in place of the square root, and "sure" also looks
//! at the third. Its numbers come from openly licensed labels, see `../../SOURCES.md`.
//!
//!     exam --candidate --sums FILE [FILE ...]

mod profiles;
mod sure;

use library_key::FoundKey;
use library_key::notes::Heard;
use library_types::Key;

pub const SURE: f64 = 0.7;

pub fn judge(heard: &Heard) -> Option<FoundKey> {
    // No key for the same tracks as in the library.
    library_key::judge(heard)?;
    let chances = profiles::chances(&heard.notes);
    let (key, chance) = Key::all().zip(chances).max_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(FoundKey { key, sure: sure::of(&heard.notes, key, chance) })
}
