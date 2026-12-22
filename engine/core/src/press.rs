use crate::{Beats, Track};
use std::sync::Arc;

/// What the owner can do. Later steps of the plan add loops, tempo, key lock and the wheel.
#[derive(Debug, Clone)]
pub enum Press {
    /// Put this track on the deck, instead of the one that is there.
    Load(Loaded),
    /// The Play button goes down.
    Play,
    /// The Cue button goes down.
    CueDown,
    /// The Cue button comes back up.
    CueUp,
    /// Quantize is switched on or off.
    Quantize(bool),
}

/// A track with its beats.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub track: Arc<Track>,
    pub beats: Arc<Beats>,
}

/// The longest time between what is heard and what is made, in seconds. No sound card we play on comes near it.
pub const HEARD_MAX: f64 = 1.0;

/// A press, with the two moments that matter. Both are output frames.
#[derive(Debug, Clone)]
pub struct Stamped {
    pub press: Press,
    /// When the press takes effect. If that frame is already made, the press takes effect at the next one.
    pub at: u64,
    /// What was leaving the speaker when the owner pressed. Never after `at`. The deck takes one that is more than
    /// [`HEARD_MAX`] seconds before the press takes effect as that old.
    pub heard: u64,
}
