//! A few seconds or half a minute of what the DJ is about to do. Nothing in it has happened yet: when something breaks
//! meanwhile, the rest of it is dropped and the DJ thinks again.

use super::world::World;
use super::{Do, Song};
use crate::dice::Dice;
use mixer_core::{Channel, Control};

/// A moment at which a failure would hurt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Moment {
    FirstSeconds,
    LastSeconds,
    Blend,
    BassSwap,
    SliderClosed,
    SliderMoves,
    Loading,
    /// A song has just begun to play.
    FirstSecond,
    Loop,
    TinyLoop,
    /// In the last 30 seconds of a song.
    LastOfSong,
    Scratch,
    OnlySong,
    EchoTail,
    InTheHeadphones,
    /// Nobody chose it, so it can be any of the others too.
    Any,
}

impl Moment {
    pub fn words(self) -> &'static str {
        match self {
            Moment::FirstSeconds => "in the first seconds",
            Moment::LastSeconds => "in the last seconds",
            Moment::Blend => "in the middle of a blend",
            Moment::BassSwap => "exactly at the bass swap",
            Moment::SliderClosed => "when a slider has just reached 0",
            Moment::SliderMoves => "while a slider moves",
            Moment::Loading => "while a song loads",
            Moment::FirstSecond => "in the first second of a song",
            Moment::Loop => "in a loop",
            Moment::LastOfSong => "when a song is nearly over",
            Moment::TinyLoop => "in a loop below 1/8 of a beat",
            Moment::Scratch => "during a scratch",
            Moment::OnlySong => "while it is the only song in the room",
            Moment::EchoTail => "during the tail of the echo",
            Moment::InTheHeadphones => "while a song is only in the headphones",
            Moment::Any => "at any moment",
        }
    }

    /// The same, for a failure that came by chance in the second after it.
    pub fn near(self) -> &'static str {
        match self {
            Moment::FirstSeconds => Moment::FirstSeconds.words(),
            Moment::LastSeconds => Moment::LastSeconds.words(),
            Moment::Blend => "less than 1 s after the middle of a blend",
            Moment::BassSwap => "less than 1 s after a bass swap",
            Moment::SliderClosed => "less than 1 s after a slider has reached 0",
            Moment::SliderMoves => "less than 1 s after a slider has moved",
            Moment::Loading => "less than 1 s after a song began to load",
            Moment::FirstSecond => "less than 1 s after a moment in the first second of a song",
            Moment::Loop => "less than 1 s after a loop",
            Moment::LastOfSong => "less than 1 s after a moment near the end of a song",
            Moment::TinyLoop => "less than 1 s after a loop below 1/8 of a beat",
            Moment::Scratch => "less than 1 s after a scratch",
            Moment::OnlySong => "less than 1 s after a moment with only one song in the room",
            Moment::EchoTail => "less than 1 s after the tail of an echo",
            Moment::InTheHeadphones => "less than 1 s after a moment with a song only in the headphones",
            Moment::Any => Moment::Any.words(),
        }
    }
}

/// What the DJ knows about a deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ready {
    /// The room has heard its song already, or it is the wrong one.
    Nothing,
    Loaded,
    /// The cue point stands where the song should begin.
    Cued,
    /// The DJ has heard it together with the other one, in the headphones.
    Checked,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Press(Channel, Do),
    Turn(Control, f32),
    Say(String),
    Ready(Channel, Ready),
    /// The song of this deck is the one that the room should hear now.
    Main(Channel),
    /// A blend from one deck to the other begins, or is over.
    Blend(Option<(Channel, Channel)>),
    /// This deck stays in a loop until the next song is ready.
    Hold(Option<Channel>),
}

#[derive(Debug, Clone)]
pub struct Chunk {
    pub acts: Vec<(f64, Act)>,
    /// When, and which deck it is about.
    pub moments: Vec<(f64, Moment, Channel)>,
    pub until: f64,
    /// How everything stands after the acts so far.
    pub then: World,
}

/// Microseconds are enough for a hand, and easy to read.
pub fn tidy(at: f64) -> f64 {
    (at * 1e6).round() / 1e6
}

impl Chunk {
    pub fn new(world: &World) -> Chunk {
        Chunk { acts: Vec::new(), moments: Vec::new(), until: world.now, then: world.clone() }
    }

    fn add(&mut self, at: f64, act: Act) -> f64 {
        let at = tidy(at);
        self.acts.push((at, act));
        self.until = self.until.max(at);
        at
    }

    /// The presses of one deck must come in the order of time.
    pub fn press(&mut self, at: f64, on: Channel, what: Do, songs: &[Song]) {
        let at = self.add(at, Act::Press(on, what));
        self.then.press(at, on, what, songs);
        if let Do::Scratch(lasts, ..) | Do::Edge(lasts, ..) = what {
            self.until = self.until.max(at + lasts);
        }
    }

    /// Says whether that was a new place.
    pub fn turn(&mut self, at: f64, control: Control, value: f32) -> bool {
        let new = self.then.knob(control) != value;
        if new {
            self.add(at, Act::Turn(control, value));
            self.then.turn(control, value);
        }
        new
    }

    /// A hand moves a knob or a slider for so long. It starts and ends softly and never goes quite evenly. The mixer gets
    /// at most 100 places a second, and only new ones: a slider knows 1,024 of them. Says when it came
    /// to its last place, which can be a little before the hand is done.
    pub fn hand(&mut self, dice: &mut Dice, at: f64, lasts: f64, control: Control, to: f32) -> f64 {
        let from = f64::from(self.then.knob(control));
        let (low, _, high) = control.range();
        let grain = f64::from(high - low) / 1023.0;
        let steps = (lasts * 100.0).floor().max(1.0) as usize;
        let mut there = at;
        let (sway, turns) = (dice.between(-0.03, 0.03), dice.between(1.0, 3.0));
        for step in 1..steps {
            let x = step as f64 / steps as f64;
            let soft = x * x * (3.0 - 2.0 * x) + sway * (std::f64::consts::TAU * turns * x).sin() * x * (1.0 - x) * 4.0;
            let value = from + (f64::from(to) - from) * soft.clamp(0.0, 1.0);
            let value = (value / grain).round() * grain;
            if self.turn(at + lasts * x, control, (value as f32).clamp(low, high)) {
                there = at + lasts * x;
            }
        }
        if self.turn(at + lasts, control, to) {
            there = at + lasts;
        }
        self.until = self.until.max(at + lasts);
        there
    }

    pub fn say(&mut self, at: f64, words: impl Into<String>) {
        self.add(at, Act::Say(words.into()));
    }

    pub fn note(&mut self, at: f64, act: Act) {
        self.add(at, act);
    }

    pub fn moment(&mut self, at: f64, moment: Moment, on: Channel) {
        self.moments.push((at, moment, on));
    }

    pub fn wait_until(&mut self, at: f64) {
        self.until = self.until.max(tidy(at));
    }
}
