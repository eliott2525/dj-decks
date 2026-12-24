//! The echo, in time with the beat. The rules are 60 to 67 in `mixer/SPEC.md`.

use crate::Wide;

#[derive(Debug, Clone)]
pub(crate) struct Echo {}

impl Echo {
    /// Reserves all of its memory, for the longest time and this rate.
    pub(crate) fn new(_rate: u32) -> Self {
        Self {}
    }

    /// Starts a step of `frames` frames. `seconds` is the time between two echoes, up to [`crate::mixer::LONGEST_ECHO`].
    pub(crate) fn step(&mut self, _seconds: f64, _frames: usize) {}

    /// Takes what goes into the echo and leaves only the echoes in its place, without the sound itself.
    pub(crate) fn run(&mut self, sound: &mut [Wide]) {
        sound.fill([0.0; 2]);
    }
}
