//! Two live sounds into the mixer, and both of its sounds out of one card.
//!
//! What it must do is in `mixer/SPEC.md`, "Live sounds", rules 100 and up. It opens no sound card itself: a program gives it
//! blocks of numbers, and each of them comes from a card, a network, another program or a test.
//!
//! - [`input`] makes the two ends of one player that has a clock of its own: a [`Feed`] for the thread that receives its
//!   sound, and an [`Inlet`] for the mixer;
//! - [`LiveMixer`]: everything that runs in the callback of the mixer's card;
//! - [`Shared`]: what a window or a log may turn and see, from any other thread. [`View`] says it in plain words;
//! - [`pretend`]: players and cards that exist only in software.
//!
//! Words used everywhere, besides those of `mixer_core`:
//!
//! - a **piece** is what a player sends in one go, and a **block** is what the mixer's card asks for in one go;
//! - the **reserve** is the sound of a player that has arrived and hasn't been played yet;
//! - the **line** is how much of it there should be. It is also the delay.
#![forbid(unsafe_code)]
// This code runs inside a sound card's deadline and must never panic, so the usual ways to do it are errors here.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::todo)
)]

mod between;
mod inlet;
mod level;
mod live;
mod pace;
pub mod pretend;
mod reserve;
mod view;

pub use inlet::{Blocks, Inlet, input};
pub use level::MOST_TRIM;
pub use live::{IN, LiveMixer, OUT, Shared, Source};
pub use pace::FASTEST;
pub use reserve::{Feed, WrongRate};
pub use view::{Card, Seen, State, View, Watch};

/// Nanoseconds on a clock of this computer that never jumps back. Every [`Feed`] and the mixer's card use the same one.
pub type Nanos = u64;

/// How long some frames last.
pub(crate) fn nanos(frames: usize, rate: u32) -> Nanos {
    frames as u64 * 1_000_000_000 / u64::from(rate.max(1))
}
