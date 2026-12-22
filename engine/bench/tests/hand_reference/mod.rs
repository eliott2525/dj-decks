//! A second deck for the hand on the wheel, from "Exact rules: the hand on the wheel" in `engine/SPEC.md`. It is written
//! to be obviously right, one output frame at a time, and it is slow. The number of each rule is next to its code.
//!
//! It knows Load, Play, Pause, Cue, Loop in, Quantize, Tempo, the hand and another sound card. It has no Loop out, and of key
//! lock it only knows when the sound is read directly. The tests of those rules (67, 69 and 70) have their values worked
//! out by hand, or compare the real deck with itself.
//!
//! Where the rules allow two readings, `hand_rules.rs` says which one is taken here, and why.

// Each test file uses only some of these.
#![allow(dead_code)]

pub mod compare;
mod deck;
pub mod path;
pub mod tools;

// The edge cases need no mistakes, and so on.
#[allow(unused_imports)]
pub use deck::{FADED, FILTERED, HandDeck, Mistake, Near, Open, Place};
