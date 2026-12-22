//! The shape of a track, to draw it.

use deck_core::Track;

/// Frames in one column of a [`Shape`].
pub const COLUMN: u64 = 256;

/// The lowest and the highest number in each piece of [`COLUMN`] frames, over both sides. It grows while the track is
/// being decoded.
#[derive(Debug, Default)]
pub struct Shape {}

impl Shape {
    pub fn new() -> Shape {
        todo!()
    }

    /// Reads what was decoded since the last call, at most `budget` frames, and returns how many it read. The window
    /// calls it each time it draws, so a long track never makes it wait.
    pub fn update(&mut self, track: &Track, budget: u64) -> u64 {
        todo!()
    }

    /// The finished columns, from the start of the track. The last one may be shorter, once the track is complete.
    pub fn columns(&self) -> &[[f32; 2]] {
        todo!()
    }

    /// The lowest and the highest number between two places, in frames. `[0.0, 0.0]` where nothing was read yet.
    /// Whole columns are used, so it can take in up to [`COLUMN`] frames more on each side.
    /// It is fast enough to be called for each point of a wide window, also when the whole track is in view.
    pub fn between(&self, from: f64, to: f64) -> [f32; 2] {
        todo!()
    }
}
