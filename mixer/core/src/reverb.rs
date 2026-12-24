//! The reverb. The rules are 60, 61, 66 and 67 in `mixer/SPEC.md`.

use crate::Wide;

#[derive(Debug, Clone)]
pub(crate) struct Reverb {}

impl Reverb {
    /// Reserves all of its memory, for this rate.
    pub(crate) fn new(_rate: u32) -> Self {
        Self {}
    }

    /// Starts a step of `frames` frames. `length` goes from 0 to 1.
    pub(crate) fn step(&mut self, _length: f64, _frames: usize) {}

    /// Takes what goes into the reverb and leaves only what comes back in its place, without the sound itself.
    pub(crate) fn run(&mut self, sound: &mut [Wide]) {
        sound.fill([0.0; 2]);
    }
}
