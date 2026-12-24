//! The mixer, without files, windows or sound cards. Two stereo sounds go in. The sound for the room and the sound for the
//! headphones come out.
//!
//! What it must do is in `mixer/SPEC.md`. This crate holds the interface that every other part uses:
//!
//! - [`Control`]: everything a hand can turn, with its range;
//! - [`Move`]: where a control stands now, and from which moment;
//! - [`Mixer`]: turns two sounds into two others;
//! - [`Meters`]: how loud it is, for the lights;
//! - [`Outputs`]: puts the two on the numbered outputs of a sound card.
//!
//! Words used everywhere:
//!
//! - a **frame** is one number for the left speaker and one for the right;
//! - an **output frame** counts the frames that the mixer has made since it exists;
//! - a **step** is a short piece of 16 to 64 frames, about a third of a millisecond. The mixer looks at its controls once
//!   per step, and moves every volume without a corner in between.
#![forbid(unsafe_code)]
// Code that makes sound must never panic (rule 3 of the engine's rules), so the usual ways to do it are errors here.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::todo)
)]

mod control;
mod echo;
mod eq;
mod filter;
mod follow;
mod limiter;
mod math;
mod meter;
mod mixer;
mod outputs;
mod reverb;
mod section;

pub use control::{Channel, Control, Move, ROOM};
pub use limiter::{CEILING, LOOK_AHEAD_MS};
pub use meter::Meters;
pub use mixer::{HEADROOM, LOUDEST, Mixer, QUIETEST};
pub use outputs::{Listen, Outputs};

/// One number for the left speaker, one for the right. Full volume is 1.0.
pub type Frame = [f32; 2];

/// No sound.
pub const SILENCE: Frame = [0.0, 0.0];

/// A frame inside the mixer. The middle of the mixer has room for sounds far above full volume, and rounds far below
/// anything a converter can play.
pub(crate) type Wide = [f64; 2];

/// The longest step, in frames.
pub(crate) const LONGEST_STEP: usize = 64;

/// How many frames a step has at this rate: 16 up to 48 kHz, 32 up to 96 kHz, 64 above.
pub(crate) fn step_frames(rate: u32) -> usize {
    match rate {
        0..=48_000 => 16,
        48_001..=96_000 => 32,
        _ => LONGEST_STEP,
    }
}
