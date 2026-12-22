//! A second deck for slip, from rules 71 to 94 of `engine/SPEC.md` and the earlier rules they build on. It is written to
//! be obviously right, one output frame at a time, and it is slow. The number of each rule is next to its code.
//!
//! The main idea: the ghost is a whole [`Runner`](deck::Runner), the same thing that moves the deck itself. An action makes
//! a copy of it, and a return puts it back. So the ghost can't move in another way than a deck that simply plays. A loop that
//! was turned on in slip has a second place, which moves by the same steps and goes round.
//!
//! It knows every press, the hand and the nudges. It has no decoder and no sound of key lock. The tests for those have
//! their values worked out by hand.
//!
//! Where the rules allow two readings, `slip_rules.rs` says which one is taken here, and why.

// Each test file uses only some of these.
#![allow(dead_code)]

pub mod deck;
#[path = "../hand_reference/path.rs"]
mod path;
pub mod plan;
pub mod tools;

pub use deck::{Mistake, SlipDeck};
