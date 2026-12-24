//! Whole nights on the real deck, with the real decoder and the real library: hundreds of songs one after the other, files
//! that are damaged, loads that are given up, and a stick that is pulled out while its song plays.
//!
//! - [`night::night`] runs on a pretend clock, much faster than the music, and compares each number of the sound with a
//!   deck that never hears of a stick.
//! - [`real::real`] does the same on the real clock, without a sound card, and looks for holes and late blocks.
//!
//! A disk that really gives errors is in `decks-torture playing`. What each of them can't see is said where it is made.
#![forbid(unsafe_code)]

pub mod deck;
pub mod dice;
pub mod hurt;
pub mod look;
pub mod night;
pub mod real;
pub mod songs;
pub mod world;
