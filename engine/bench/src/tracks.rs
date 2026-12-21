//! Sounds we calculate ourselves. They are always the same, and never louder than full volume.
//!
//! In every one of them the left and right sides differ, so a deck that swaps or mixes them is caught.

use deck_core::Frame;

/// A track where each frame encodes its own place, so [`place`] can say which frame of the track was read.
/// Works for tracks of up to [`deck_core::MAX_FRAMES`] frames. The first frame of the list is number `first`.
pub fn places(first: u64, frames: usize) -> Vec<Frame> {
    todo!()
}

/// The place encoded in a frame that comes from [`places`], bit for bit. `None` for anything else: silence, a blend of
/// two places, a frame made quieter, left and right swapped. A wrong answer must be rarer than one in ten thousand.
pub fn place(frame: Frame) -> Option<u64> {
    todo!()
}

/// Several steady low notes at once, all below 200 Hz, with nothing that starts or stops. Peaks near full volume.
/// Above 3 kHz there is less than -120 dB, so anything louder that comes out up there was made by the deck.
pub fn low_notes(rate: u32, frames: usize) -> Vec<Frame> {
    todo!()
}

/// One kick drum at each of `at`, in frames, with silence in between. A kick can start between two frames.
/// Each one starts sharply and lasts about 200 ms. The same kick every time, apart from the part of a frame.
pub fn kicks(rate: u32, frames: usize, at: &[f64]) -> Vec<Frame> {
    todo!()
}

/// One pure note. `level` is its peak, 1.0 for full volume. Right is a quarter of a turn behind left.
pub fn note(rate: u32, frames: usize, hz: f64, level: f64) -> Vec<Frame> {
    todo!()
}
