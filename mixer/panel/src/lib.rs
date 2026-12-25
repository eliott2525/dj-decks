//! From the hand to the sound: what the board of the mixer's knobs says becomes numbers for the controls of the mixer, and
//! what the mixer does becomes lights.
//!
//! What it must do is in `mixer/SPEC.md`, "The hands", rules 120 and up. It opens no cable, starts no thread and has no
//! clock. A program gives it the news of the board and the time:
//!
//! - [`Panel::news`] takes one [`News`](board_message::mixer::News), and [`Panel::tick`] the time that goes by. Both give
//!   the numbers that the mixer has to know;
//! - [`Panel::silent`]: nobody hears the mixer now, so everything may jump;
//! - [`Panel::says`]: what happened, as a sentence;
//! - [`Panel::orders`] gives the [`Orders`](board_message::mixer::Orders) for the board;
//! - [`Marks`] says which place of a real knob is its left end, its middle and its right end.
//!
//! Once it is made, nothing in it panics, waits or reserves memory, so it can also run in the callback of the card.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::todo)
)]

mod effect;
mod hand;
mod lights;
mod marks;
mod panel;
mod say;

pub use effect::{BEATS, LONGEST_MS, SHORTEST_MS};
pub use hand::{HAND_MS, LONGEST_STEP, SLIDER_MS, WALK_MS};
pub use marks::{Mark, Marks};
pub use panel::Panel;
pub use say::{Say, name};

/// Microseconds on the clock of the mixer, the same one as in the news.
pub type Micros = u64;
