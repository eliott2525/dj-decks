//! Measures the wheel of the button board: which way it counts, how many steps a turn has, the touch, how it runs out, and
//! which messages are missing. It only reads. Everything goes through the reader and the rules of the player, so a number
//! here is what the player would do.
//!
//! A wheel that turns now and a recording go the same way: first into lines of a tape, then into a [`Report`].
#![forbid(unsafe_code)]

mod check;
#[cfg(target_os = "linux")]
pub mod live;
mod measure;
pub mod pretend;
mod sheet;
mod watch;

pub use check::{Check, Mark, Report, still_enough};
pub use measure::{Push, Run, pushes, run, speeds};
pub use sheet::sheet;
pub use watch::{PAUSED, PLAYS, Point, Seen, Touch, Watch};
