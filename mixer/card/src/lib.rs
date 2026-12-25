//! Does the mixer's sound card do what we think, before anybody listens? The card measures itself: cables bring its outputs
//! back to its own inputs, and this program says yes or NO, with numbers. `README.md` is for the person with the card.
//!
//! - [`guard`]: the last stage before the card. Nothing above [`guard::LIMIT`] gets through, and nothing else makes a
//!   [`guard::Quiet`], which is all that a card takes;
//! - [`card`]: what a sound card is here. [`pretend`] is one that exists only in software, `real` opens one through ALSA;
//! - [`worker`]: makes one block after the other, and measures. It never waits for a person, a file or the checks;
//! - [`desk`]: the two ways to run it: in a thread of its own, or in calculated time;
//! - [`checks`]: asks the person, plays a note, judges, and stops at the first NO;
//! - [`log`], [`wav`]: what is left afterwards.
//!
//! A **window** is half a second in which everything is measured. A **block** is what the card asks for in one go.
#![deny(unsafe_code)]

pub mod card;
pub mod checks;
pub mod desk;
#[cfg(target_os = "linux")]
pub mod find;
pub mod guard;
pub mod log;
pub mod measure;
pub mod mistakes;
pub mod person;
pub mod pretend;
#[cfg(all(feature = "alsa", target_os = "linux"))]
pub mod real;
pub mod tone;
pub mod wav;
pub mod worker;

pub use mixer_live::Nanos;

/// Frames per second. The only rate that is used here.
pub const RATE: u32 = 48_000;

/// How many inputs and outputs we look at. A card may have more.
pub const FOUR: usize = 4;

/// A factor in dB. Nothing at all is shown as -150.
pub fn db(x: f64) -> f64 {
    if x > 0.0 { (20.0 * x.log10()).max(-150.0) } else { -150.0 }
}

/// The factor of some dB.
pub fn factor(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0)
}
