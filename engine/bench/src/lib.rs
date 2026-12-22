//! The test bench: it presses the buttons of a [`deck_core::Deck`] from a script, keeps the sound, and measures it.
//! It needs no sound card and runs faster than real time.
//!
//! - [`tracks`]: sounds we calculate ourselves, so we know exactly what must come out;
//! - [`run`]: plays a script on a deck, in blocks of any size, and times each block;
//! - [`measure`]: what came out, against what should have;
//! - [`guard`]: catches memory reserved or freed inside the code that makes sound;
//! - [`pretend`]: small decks that are right, or wrong in one known way, to test the bench itself;
//! - [`report`]: measures a deck against every target of the spec.
//!
//! What is measured and the targets are in `engine/SPEC.md`, "How we measure".

pub mod guard;
pub mod measure;
pub mod pretend;
pub mod report;
pub mod run;
pub mod tracks;
