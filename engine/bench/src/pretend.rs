//! Small decks that are right, or wrong in one known way. They test the bench, not the engine.

use deck_core::{Deck, Frame, Loaded, Stamped, Status, Track};
use std::sync::Arc;

/// What is wrong with a [`Pretend`] deck.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fault {
    /// It is right.
    None,
    /// Each jump is a cut, without a blend.
    Click,
    /// After the first jump, everything comes this many milliseconds too late.
    Late(f64),
    /// Every note is too high by this many cents. The track is also that much faster.
    Pitch(f64),
    /// Once, in the block that holds the middle of the first jump, it wastes this share of the block's deadline.
    Slow(f64),
}

/// Plays one track from output frame 0, and jumps where it is told to. It ignores every press.
///
/// It is written to be obviously right and not to be fast or complete: the real engine must not be built on it.
#[derive(Debug)]
pub struct Pretend {}

impl Pretend {
    /// `jumps` are pairs: at this output frame, go on from that track frame. They are in order and at least 50 ms apart.
    /// A right deck blends the old place into the new one during the 10 ms that end at the jump, with a curve that
    /// adds nothing above 3 kHz. From the jump on, the sound is exactly the track.
    /// Output frame 0 is track frame 0. `rate` is the output rate, and the same as the track's.
    pub fn new(track: Arc<Track>, rate: u32, jumps: &[(u64, u64)], fault: Fault) -> Pretend {
        todo!()
    }
}

impl Deck for Pretend {
    fn press(&mut self, _: Stamped) -> Result<(), Stamped> {
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        todo!()
    }

    fn status(&self) -> Status {
        todo!()
    }

    fn take_back(&mut self) -> Option<Loaded> {
        None
    }

    fn set_rate(&mut self, _: u32) {}
}
