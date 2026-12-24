use crate::{Beats, Track};
use std::sync::Arc;

/// What the owner can do with the buttons and the slider. The wheel has its own way in, [`Hand`](crate::Hand).
#[derive(Debug, Clone)]
pub enum Press {
    /// Put this track on the deck, instead of the one that is there.
    Load(Loaded),
    /// New beats for the track that is on the deck (rule 23a). Nothing else changes: not the sound, the place, the cue
    /// point, the marked start or the loop. From then on each press uses these beats. The old ones come back through
    /// [`Deck::take_back`](crate::Deck::take_back), together with the track, which stays on the deck. Without a track, the
    /// press does nothing, and the new beats come back with an empty track.
    Beats(Arc<Beats>),
    /// The Play button goes down.
    Play,
    /// The Cue button goes down.
    CueDown,
    /// The Cue button comes back up.
    CueUp,
    /// Quantize is switched on or off.
    Quantize(bool),
    /// Marks the start of a loop, and moves the cue point there (rule 27).
    LoopIn,
    /// Marks the end, and turns the loop on (rule 28).
    LoopOut,
    /// Turns the loop off (rule 29). A button of its own: if one button did both, a contact that bounces would turn the
    /// loop on and off again.
    LoopExit,
    /// Moves the tempo slider: 0.04 is 4% faster. More than [`TEMPO_MAX`] either way counts as that much, and a value
    /// that isn't a number does nothing (rules 40 to 47).
    Tempo(f64),
    /// Keeps the pitch of the track when the tempo changes, or lets it follow (rules 48 to 54).
    KeyLock(bool),
    /// A loop of this many beats, in one press. With a loop on, it gets this size (rules 75 and 76). From [`BEATS_MIN`] to
    /// [`BEATS_MAX`]: any other value does nothing.
    LoopBeats(f64),
    /// Makes the loop that is on half as long (rule 76).
    LoopHalve,
    /// Makes the loop that is on twice as long (rule 76).
    LoopDouble,
    /// Moves the track by this many beats, backwards when it is below 0 (rules 78 to 82). Its size has the same limits as
    /// [`Press::LoopBeats`].
    Jump(f64),
    /// The two nudge keys: 0.02 makes the track 2% faster until the next one of these. 0 when no key is held. More than
    /// [`BEND_MAX`] either way counts as that much, and a value that isn't a number does nothing (rule 83).
    Bend(f64),
    /// Slip is switched on or off (rules 87 to 93). A new track switches it off.
    Slip(bool),
}

/// The smallest loop and beat jump, in beats (rule 71).
pub const BEATS_MIN: f64 = 1.0 / 32.0;

/// The biggest automatic loop and beat jump, in beats. A loop can be doubled to more than that (rules 71 and 76).
pub const BEATS_MAX: f64 = 64.0;

/// The biggest change of speed by a nudge key, either way (rule 83).
pub const BEND_MAX: f64 = 0.16;

/// The biggest change of tempo, either way.
pub const TEMPO_MAX: f64 = 0.16;

/// How long the speed takes to get to a new tempo, in milliseconds (rule 41).
pub const TEMPO_MS: f64 = 10.0;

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
