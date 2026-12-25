//! The player's side of the button board. `board-message` turns the bytes of the cable into news: which button, when. This
//! part turns the news into what the player does: a press, a click of the knob, a tempo, a hand on the record, a nudge.
//!
//! No threads and no clock, and only [`port`] knows Linux. The rules are in `../SPEC.md`, under "The button board".
#![deny(unsafe_code)]

mod feel;
mod moves;
#[cfg(target_os = "linux")]
pub mod port;
mod wheel;

pub use feel::Feel;
pub use moves::{Does, Edge, Moves, Top, button};

/// Microseconds on the clock of the player, as in `board-message`.
pub type Micros = u64;
