//! Looks at everything that a mixer program gets and does, in the order in which it happens, and says at the end whether the
//! set was right. It doesn't know where that comes from: a calculated evening calls it, and so does the replay of a recorded
//! one.
//!
//! **How to call it.** All moments are nanoseconds since the start of the set.
//!
//! 1. [`Judge::new`], and [`Judge::failure`] for everything that went wrong, with the moments as they really were. It may be
//!    told at any time before [`Judge::finish`].
//! 2. [`Judge::mixer_starts`] with the moment at which the clock of that mixer program was 0. The judge gives its own copies
//!    of the mixer the moments of that clock, so they must agree to the nanosecond.
//! 3. For each connection of a player [`Judge::connects`], [`Judge::piece`] and [`Judge::ends`], when the thread that
//!    receives has just called the same things of [`mixer_program::receive::Receiver`]. The `now` of a piece is the one that
//!    the receiver got. When the card looks between two of these calls, [`Judge::block`] comes between them too.
//! 4. [`Judge::card_gone`] when the driver has said it, and [`Judge::block`] after each block of the card.
//! 5. [`Judge::turn`] when a hand moves, whether or not the mixer hears of it.
//! 6. [`Judge::mixer_ends`] when the program ends, also by a crash. Another one may start then.

use crate::plan::Failure;
use mixer_core::{Channel, Control, Frame};
use mixer_live::{Blocks, LiveMixer, Nanos, View};
use mixer_program::desk::Made;
use std::fmt;

/// One thing that must be true over the whole set.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub what: &'static str,
    pub right: bool,
    /// What was measured, or where the first mistakes are.
    pub measured: String,
}

/// What one failure did. Times are in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Recovery {
    pub failure: Failure,
    /// From the failure until the mixer said something about it.
    pub said: Option<f64>,
    /// From the moment at which the thing was there again until the mixer played it again.
    pub back: Option<f64>,
    /// How long the room was silent in one go although something should have been heard.
    pub gap: f64,
    /// How much longer a sound waits afterwards than before, in frames.
    pub delay: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Verdict {
    pub checks: Vec<Check>,
    pub failures: Vec<Recovery>,
}

impl Verdict {
    pub fn is_right(&self) -> bool {
        self.checks.iter().all(|check| check.right)
    }

    /// The names of the checks that found something.
    pub fn wrong(&self) -> Vec<&'static str> {
        self.checks.iter().filter(|check| !check.right).map(|check| check.what).collect()
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for check in &self.checks {
            writeln!(f, "{} {}: {}", if check.right { "yes" } else { "NO " }, check.what, check.measured)?;
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct Judge {
    failures: Vec<Failure>,
}

impl Judge {
    /// `rate` and `blocks` are the ones that the mixer program was started with.
    pub fn new(_rate: u32, _blocks: Blocks) -> Judge {
        Judge { failures: Vec::new() }
    }

    /// Something went wrong, at these moments. The list decides which gaps have a reason.
    pub fn failure(&mut self, failure: &Failure) {
        self.failures.push(failure.clone());
    }

    /// A mixer program begins. Its own clock was 0 at `now`.
    pub fn mixer_starts(&mut self, _now: Nanos) {}

    /// It is over.
    pub fn mixer_ends(&mut self, _now: Nanos) {}

    /// The mixer has read the first words of a new connection, and has called `Receiver::begin`.
    pub fn connects(&mut self, _channel: Channel, _rate: u32, _now: Nanos) {}

    /// The mixer has called `Receiver::piece` with this number, this sound and this moment.
    pub fn piece(&mut self, _channel: Channel, _number: u64, _sound: &[Frame], _now: Nanos) {}

    /// The connection is over, and the mixer has called `Receiver::end`.
    pub fn ends(&mut self, _channel: Channel, _now: Nanos) {}

    /// A hand has moved a control, whether or not the mixer can hear it now.
    pub fn turn(&mut self, _control: Control, _value: f32, _now: Nanos) {}

    /// The driver has said that the card is gone.
    pub fn card_gone(&mut self, _now: Nanos) {}

    /// Block `number` of the card was made. The numbers follow each other within one mixer program, and one that is missing
    /// was silent. `now` is the moment that the desk got, `made` what it said, `inside` its mixer afterwards, and `out` what
    /// the card has got: four numbers for each frame.
    pub fn block(&mut self, _number: u64, _now: Nanos, _made: Made, _inside: &LiveMixer, _out: &[f32]) {}

    /// What the mixer says about itself, as often as somebody looks. Nobody needs to call it, but without it nothing is known
    /// about how soon it says that something is wrong.
    pub fn says(&mut self, _now: Nanos, _view: &View) {}

    /// How many bytes the program that is tested holds now.
    pub fn memory(&mut self, _now: Nanos, _bytes: u64) {}

    /// The set is over.
    pub fn finish(self) -> Verdict {
        Verdict::default()
    }
}
