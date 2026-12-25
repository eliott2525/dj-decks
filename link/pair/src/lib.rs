//! Two whole players, each a program of its own. One has the stick, and the other one plays from it.
//!
//! - [`lend`] is what the player with the stick adds: it reads its stick for the other one.
//! - [`borrow`] is what the player without a stick has in place of `deck_shelf::Shelf`.
//! - [`player`] is one player: the real screen, the real deck and the real engine, with a pretend sound card.
//! - [`stand`] is for a test: it makes the stick, starts both players, and is the cable between them.
//!
//! What this is, and what it isn't, is in `../README.md`.
#![forbid(unsafe_code)]

pub mod borrow;
pub mod lend;
pub mod player;
pub mod stand;

use decks_types::Library;
use std::fmt::Write;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The folder at the top of a stick that our Mac app wrote.
const DECKS: &str = "DECKS";

/// A checksum of all that a library says. Both players have the same version of this program, so they get the same one.
fn sum_of(library: &Library) -> u64 {
    struct Sum(blake3::Hasher);
    impl Write for Sum {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            self.0.update(text.as_bytes());
            Ok(())
        }
    }
    let mut sum = Sum(blake3::Hasher::new());
    // It can't fail: `write_str` never does.
    let _ = write!(sum, "{library:?}");
    let [a, b, c, d, e, f, g, h, ..] = *sum.0.finalize().as_bytes();
    u64::from_le_bytes([a, b, c, d, e, f, g, h])
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}
