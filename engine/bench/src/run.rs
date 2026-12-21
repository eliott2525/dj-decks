//! Plays a script on a deck and keeps everything that came out.

use deck_core::{Deck, Frame, Loaded, Press, Stamped, Status};
use std::path::Path;

/// Presses at known moments.
#[derive(Debug, Clone, Default)]
pub struct Script {
    /// In the order the owner did them.
    pub presses: Vec<Stamped>,
    /// How long to play, in output frames.
    pub frames: u64,
}

impl Script {
    pub fn new(frames: u64) -> Script {
        Script { presses: Vec::new(), frames }
    }

    /// Adds a press that takes effect at output frame `at`, made while the owner was hearing that same frame.
    pub fn press(self, at: u64, press: Press) -> Script {
        self.press_heard(at, at, press)
    }

    /// Adds a press that takes effect at `at`, made while the owner was hearing the older output frame `heard`.
    pub fn press_heard(mut self, at: u64, heard: u64, press: Press) -> Script {
        self.presses.push(Stamped { press, at, heard });
        self
    }
}

/// How the sound card asks for sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocks {
    /// Always this many frames.
    Same(usize),
    /// These sizes, over and over. A 0 is allowed as long as one of them isn't.
    Cycle(Vec<usize>),
}

/// What came out of a deck.
#[derive(Debug, Clone, Default)]
pub struct Recording {
    /// Exactly as many frames as the script asked for. The last block is cut if needed.
    pub sound: Vec<Frame>,
    /// One for each block, taken just after it.
    pub blocks: Vec<Block>,
    /// The tracks the deck gave back, in order.
    pub returned: Vec<Loaded>,
}

/// One block of a recording.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    pub frames: usize,
    /// How long the deck took, in nanoseconds: the presses, the sound and the status.
    pub nanos: u64,
    pub status: Status,
}

/// Plays `script` on `deck`.
///
/// Each press is handed over just before the block that contains its `at`, the way a sound card's callback would do it.
/// A press that the deck gives back is offered again before the next block, and the presses after it wait their turn.
/// Memory reserved or freed by the deck stops the run with an error, as [`crate::guard::forbid`] does.
/// Panics if the deck still refuses a press at the end of the script, because a press was lost.
pub fn run(deck: &mut dyn Deck, script: &Script, blocks: &Blocks) -> Recording {
    todo!()
}

/// The slowest block of a script.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slowest {
    /// Which block, counted from 0.
    pub block: usize,
    pub nanos: u64,
    /// `nanos` against the time the sound card gives for a block of that size. 1.0 is late.
    pub share: f64,
}

/// Plays the same script `times` times, each time on a new deck from `make`, and keeps the fastest time of each block.
/// A deck always does the same work in the same block, so what the rest of the computer did at that moment goes away and
/// what the deck itself needs stays. Then takes the slowest block. `rate` is the output rate.
pub fn slowest(make: &dyn Fn() -> Box<dyn Deck>, script: &Script, block: usize, rate: u32, times: usize) -> Slowest {
    todo!()
}

/// Saves a recording to listen to it: a WAV file with 32-bit floats, bit for bit what the deck made.
pub fn save(sound: &[Frame], rate: u32, path: &Path) -> std::io::Result<()> {
    todo!()
}
