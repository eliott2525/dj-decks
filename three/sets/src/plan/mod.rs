//! What everybody does in a set. Nothing in here plays anything, and the same number always gives the same plan.
//!
//! All moments are seconds since the start of the set. In a real run they are a little off, because a program needs some
//! milliseconds to start. In calculated time they are exact.

use mixer_core::{Channel, Control};

/// A song that somebody calculates. Each one is on the stick of one player.
#[derive(Debug, Clone, PartialEq)]
pub struct Song {
    /// On the stick, such as `song 07`. No song has the name of another one inside its own.
    pub name: String,
    pub seed: u64,
    pub bpm: f64,
    /// The first beat of a bar, in seconds of the song.
    pub first: f64,
    pub seconds: f64,
    /// Which player has it.
    pub on: Channel,
}

/// The switch says `on`, and the two numbers are the ones of `deck-play`: percent, and beats.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Do {
    /// Puts the song with this place in [`Plan::songs`] on the deck.
    Load(usize),
    Play,
    CueDown,
    CueUp,
    LoopIn,
    LoopOut,
    LoopExit,
    LoopHalve,
    LoopDouble,
    /// An automatic loop of so many beats.
    Loop(f64),
    /// Beats, backwards when it is below 0.
    Jump(f64),
    /// Percent.
    Tempo(f64),
    /// A nudge key that is held until `Bend(0.0)`. Percent.
    Bend(f64),
    Quantize(bool),
    KeyLock(bool),
    Slip(bool),
    /// A hand on the wheel: seconds, milliseconds of music each way, times a second.
    Scratch(f64, f64, f64),
    /// The same on the edge of the wheel.
    Edge(f64, f64, f64),
}

/// A button of a player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub at: f64,
    pub what: Do,
}

/// One life of a player program: from its start to its crash or to the end of the set.
#[derive(Debug, Clone, PartialEq)]
pub struct Life {
    /// When its deck begins to run.
    pub at: f64,
    /// When it ends, by a crash or because the set is over.
    pub until: f64,
    /// The song that it is started with: a place in [`Plan::songs`]. It lands paused, at its beginning.
    pub first: usize,
    /// In the order of time, all of them between `at` and `until`.
    pub steps: Vec<Step>,
}

/// A knob, slider or button of the mixer stands somewhere else from now on. A slow hand is many of them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turn {
    pub at: f64,
    pub control: Control,
    pub value: f32,
}

/// Which program or thing fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    Player(Channel),
    Mixer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// The program ends at once and can't say or save anything. After `lasts`, somebody starts it again.
    Crash(Who),
    /// The program stands still, and then goes on as if nothing had happened.
    Freeze(Who),
    /// The cable from a player to the mixer is out. The deck itself goes on.
    Cable(Channel),
    /// The sound card of the mixer is gone, and the driver says so.
    Card,
    /// The sound card of the mixer stops asking, and nobody says anything.
    CardStalls,
    /// Nobody hears the knobs of the mixer. What a hand does meanwhile counts when they are back.
    Hands,
    /// The stick of a player is gone. What is in memory plays on, and nothing new can be loaded.
    Stick(Channel),
    /// The disk where the programs write their logs is full.
    Disk,
    /// Other programs on the same computer want all of its processors.
    Busy,
}

/// Something goes wrong at `at` and is right again after `lasts`.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub at: f64,
    pub lasts: f64,
    pub what: What,
    /// Why this moment was chosen, such as `in the middle of a blend`.
    pub moment: String,
}

/// How a clock differs from the one of the computer, in millionths: steps of (since when, how much).
pub type Drift = Vec<(f64, f64)>;

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub seed: u64,
    /// How long the set lasts.
    pub seconds: f64,
    pub songs: Vec<Song>,
    /// The lives of player A and of player B. They never overlap.
    pub lives: [Vec<Life>; 2],
    /// In the order of time.
    pub turns: Vec<Turn>,
    /// In the order of time. They can overlap.
    pub failures: Vec<Failure>,
    /// The clocks of player A, of player B and of the mixer's card.
    pub drifts: [Drift; 3],
    /// What the DJ does, in words: when, and what.
    pub diary: Vec<(f64, String)>,
}
