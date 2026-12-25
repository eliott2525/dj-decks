//! What a person may be told: which things are there, how loud the inputs are, and what nobody can know.

use crate::Nanos;
use std::fmt;

/// After this time without a block, the mixer's card counts as gone, also when nothing said so.
pub(crate) const LOST_CARD: Nanos = 200_000_000;

/// After this time without a sound, an input of the mixer's own card is called silent. In seconds.
const LONG_SILENCE: f32 = 5.0;

/// After this time in which the card brought too little in every block, it is said. In seconds.
const UNFED: f32 = 0.2;

/// The sound card of the mixer. Everything goes in and out through it, so without it nothing can play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Card {
    /// It hasn't asked for a single block yet.
    Waiting,
    Running,
    Gone,
}

/// One player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Nobody can tell, because the mixer's card isn't running.
    Unknown,
    /// This card has no such inputs.
    NoInput,
    /// It has a clock of its own and sends at another rate than the mixer's, so it can't be used.
    Refused,
    /// It has a clock of its own, and nothing has come from it yet.
    Never,
    /// It has a clock of its own, and nothing comes any more.
    Stopped,
    /// Its sound has ended because nothing came in time. For the first 100 ms nobody can say whether it is gone.
    Late,
    /// It sends, and its reserve isn't at the line yet.
    Filling,
    /// It sends and can be heard. A player on the mixer's own card is always in this state, also when its cable is out: the
    /// card then measures silence, and a break in the music looks the same.
    Playing,
}

impl State {
    /// In the order from above.
    pub(crate) const ALL: [State; 8] = [
        State::Unknown,
        State::NoInput,
        State::Refused,
        State::Never,
        State::Stopped,
        State::Late,
        State::Filling,
        State::Playing,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seen {
    pub state: State,
    /// The first of its two inputs on the mixer's own card, or 0 when it has a clock of its own.
    pub first: u32,
    /// For how many seconds its left and its right side have been silent, below -60 dB.
    pub quiet: [f32; 2],
    /// Frames in reserve, and how many there should be. Both are 0 for a player on the mixer's own card.
    pub reserve: f32,
    pub line: u32,
    /// How much faster than the card of the mixer its clock is, in millionths.
    pub ppm: f32,
    /// How often its sound came to an end.
    pub stops: u64,
    /// The rate that it wanted to send at, when that can't be used. Otherwise 0.
    pub refused: u32,
}

impl Seen {
    /// Whether it comes through the inputs of the mixer's own card.
    pub fn on_card(&self) -> bool {
        self.first > 0
    }
}

/// Everything at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub card: Card,
    /// Frames per second of the mixer.
    pub rate: u32,
    /// How often the card was away and came back.
    pub losses: u64,
    /// For how many seconds the card has brought less than it asked for.
    pub unfed: f32,
    pub outs: u32,
    /// Player A and player B.
    pub players: [Seen; 2],
    /// The peak of inputs 1 to 4: A left, A right, B left, B right. 1.0 is full volume. Nothing while the card isn't running,
    /// because the last numbers would look like sound.
    pub levels: Option<[f32; 4]>,
    /// How many numbers came in at full volume on each input. For a player on the mixer's card, more than a few means that the
    /// card is turned up too far. Otherwise it is normal for loud music.
    pub full: [u64; 4],
}

/// Notices when the card stands still. Whoever looks keeps one.
#[derive(Debug, Clone, Default)]
pub struct Watch {
    blocks: u64,
    since: Nanos,
}

impl Watch {
    pub(crate) fn card(&mut self, blocks: u64, gone: bool, now: Nanos) -> Card {
        if blocks != self.blocks {
            (self.blocks, self.since) = (blocks, now);
        }
        match blocks {
            0 => Card::Waiting,
            _ if gone || now.saturating_sub(self.since) > LOST_CARD => Card::Gone,
            _ => Card::Running,
        }
    }
}

impl View {
    /// What is wrong or missing, in sentences for a person. Nothing when both players can be heard.
    pub fn says(&self) -> Vec<String> {
        match self.card {
            Card::Waiting => return vec!["No sound card is running yet.".into()],
            Card::Gone => {
                return vec![
                    "The sound card of the mixer is gone. Neither player can be heard until it is back.".into(),
                ];
            }
            Card::Running => (),
        }
        let mut lines = Vec::new();
        if self.outs < 4 {
            lines.push("This sound card has no outputs 3 and 4. The room plays, and there are no headphones.".into());
        }
        let unfed = self.unfed >= UNFED;
        if unfed {
            lines.push(
                "The sound card runs, but it brings too little sound in, or none. Players on its inputs can't be heard."
                    .into(),
            );
        }
        let [a, b] = &self.players;
        if a.state == State::Stopped && b.state == State::Stopped {
            lines.push("Neither player sends anything any more. The mixer and its sound card still run.".into());
            return lines;
        }
        for (seen, name, other) in [(a, "A", b), (b, "B", a)] {
            let [left, right] = [seen.first, seen.first + 1];
            match seen.state {
                State::NoInput => {
                    lines.push(format!(
                        "This sound card has no inputs {left} and {right}. Player {name} can't be heard."
                    ));
                }
                State::Refused => lines.push(format!(
                    "Player {name} sends {} frames per second, and the mixer needs {}. It can't be heard.",
                    seen.refused, self.rate
                )),
                State::Never => lines.push(format!("Player {name} hasn't come yet.")),
                State::Stopped if other.state == State::Playing => lines.push(format!(
                    "Player {name} sends nothing any more. Player {} isn't touched by it.",
                    if name == "A" { "B" } else { "A" }
                )),
                State::Stopped => lines.push(format!("Player {name} sends nothing any more.")),
                State::Late => lines.push(format!("Player {name} has a gap.")),
                State::Filling => lines.push(format!("Player {name} is coming.")),
                State::Playing if seen.on_card() && !unfed => {
                    match seen.quiet.map(|quiet| quiet >= LONG_SILENCE) {
                        [true, true] => lines.push(format!(
                            "Nothing comes in on inputs {left} and {right} (player {name}). It can be a pause, a cable, a knob \
                             or a player that is off. The sound card can't tell them apart."
                        )),
                        [false, false] => (),
                        [is_left, _] => {
                            let (silent, loud) = if is_left { (left, right) } else { (right, left) };
                            lines.push(format!(
                                "Nothing comes in on input {silent}, and input {loud} has sound (player {name}). Look at the \
                                 plug and the knob of input {silent}. A track with one silent side looks the same."
                            ));
                        }
                    }
                }
                State::Playing | State::Unknown => (),
            }
        }
        lines
    }
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            State::Unknown => "not known",
            State::NoInput => "no input",
            State::Refused => "wrong rate",
            State::Never => "not yet",
            State::Stopped => "stopped",
            State::Late => "a gap",
            State::Filling => "coming",
            State::Playing => "playing",
        })
    }
}

impl fmt::Display for Card {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Card::Waiting => "waiting",
            Card::Running => "running",
            Card::Gone => "GONE",
        })
    }
}
