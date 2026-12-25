//! The engine, without files, screens or sound cards.
//!
//! What it must do is in `engine/SPEC.md`. This crate holds the interface that every other part uses:
//!
//! - [`Track`]: the list of numbers in memory, written by one thread and read by another;
//! - [`Beats`]: where the beats are;
//! - [`Press`] and [`Stamped`]: what the owner did, and when;
//! - [`Hand`] and [`Nudge`]: where the hand on the wheel is, on its top or on its edge, and when;
//! - [`Deck`]: the thing that turns presses into sound, and [`Status`], what it tells the screen;
//! - [`Engine`]: the real deck.
//!
//! Words used everywhere:
//!
//! - a **frame** is one number for the left speaker and one for the right;
//! - a **track frame** counts frames of the file, from its start;
//! - an **output frame** counts frames given to the sound card, since the deck was made.
#![forbid(unsafe_code)]
// Code that makes sound must never panic (rule 3 of the spec), so the usual ways to do it are errors here.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::todo)
)]

mod again;
mod auto_loop;
mod beat_jump;
mod beats;
mod deck;
mod edge;
mod engine;
mod fade;
mod falls;
mod ghost;
mod hand;
mod history;
mod jumps;
mod key_lock;
mod laps;
mod loops;
mod old_hand;
mod path;
mod place;
mod press;
mod ring;
mod scratch;
mod sinc;
mod sizes;
mod slip;
mod slip_return;
#[cfg(test)]
mod slip_tests;
mod stretch;
mod track;
mod voice;

pub use beats::Beats;
pub use deck::{Deck, Loop, ROOM, State, Status};
pub use engine::{Engine, START_MS, STOP_MS, frames_in};
pub use fade::{LOOP_LONG_MS, LOOP_MS, LOOP_SHORT_MS, blend, blend_at, rise};
pub use hand::{
    GONE_MAX, HAND_FAST, HAND_ROOM, HAND_SILENT, HAND_SLOW, Hand, NUDGE, NUDGE_MAX, Nudge, RELEASE_MS, REST_MS,
    TOUCH_MS, Wheel, hand_volume, soft,
};
pub use press::{BEATS_MAX, BEATS_MIN, BEND_MAX, HEARD_MAX, Loaded, Press, Stamped, TEMPO_MAX, TEMPO_MS};
pub use stretch::{KEY_LOCK_BLEND_MS, KEY_LOCK_READY_MS, MakeStretch, Stretch};
pub use track::{CHUNK, LOUDEST, MAX_FRAMES, Old, QUIETEST, TooLong, Track, TrackWriter};

/// One number for the left speaker, one for the right. Full volume is 1.0.
pub type Frame = [f32; 2];

/// No sound.
pub const SILENCE: Frame = [0.0, 0.0];
