//! Sets of two hours with two players and the mixer, while things fail. `three/README.md` says what they show.
//!
//! - [`plan`] says what everybody does: which songs, which buttons, which knobs, and what fails when. All of it comes from one
//!   number;
//! - `songs` calculates the songs and writes the sticks. They are no music that anybody made;
//! - `script` writes a plan in the language of `deck-play`, and `deck` plays the same with the real engine in calculated
//!   time;
//! - `evening` puts two decks, their cables and the real mixer together in calculated time;
//! - `judge` looks at every number that goes in and comes out, of a calculated evening and of a recorded one;
//! - `replay` plays again what the three real programs have recorded;
//! - `faults` puts mistakes in on purpose, to see whether the judge finds them.

pub mod deck;
pub mod dice;
pub mod evening;
pub mod faults;
pub mod judge;
pub mod plan;
pub mod replay;
pub mod same;
pub mod script;
pub mod songs;
pub mod stick;

/// Frames per second of everything here.
pub const RATE: u32 = 48_000;

/// Frames that a player makes and sends in one go, and frames that the card of the mixer asks for in one go.
pub const PIECE: usize = 256;
pub const BLOCK: usize = 128;
