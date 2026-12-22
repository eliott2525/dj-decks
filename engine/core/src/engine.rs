use crate::{Deck, Frame, Loaded, Stamped, Status};

/// How long a start rises, in milliseconds. The track frame at the position sounds this long after `at`.
pub const START_MS: f64 = 2.0;

/// How long a stop falls, in milliseconds.
pub const STOP_MS: f64 = 10.0;

/// The number of output frames in `ms`, to the nearest whole frame. Every part that needs a length in frames uses this.
pub fn frames_in(ms: f64, rate: u32) -> u64 {
    (ms * f64::from(rate) / 1000.0).round() as u64
}

/// The real deck. Its rules are in `engine/SPEC.md`, "Exact rules: Play, Pause, Cue and loading".
#[derive(Debug)]
pub struct Engine {}

impl Engine {
    /// A deck without a track. `rate` is the sound card's rate. Everything the deck will ever need is reserved here.
    pub fn new(rate: u32) -> Engine {
        todo!()
    }
}

impl Deck for Engine {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        todo!()
    }

    fn render(&mut self, out: &mut [Frame]) {
        todo!()
    }

    fn status(&self) -> Status {
        todo!()
    }

    fn take_back(&mut self) -> Option<Loaded> {
        todo!()
    }

    fn set_rate(&mut self, rate: u32) {
        todo!()
    }
}
