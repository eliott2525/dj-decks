//! What a person may be told: which things are there, how loud the inputs are, and what nobody can know.

use crate::Nanos;
use std::fmt;

/// After this time without a block, the mixer's card counts as gone, also when nothing said so.
pub(crate) const LOST_CARD: Nanos = 200_000_000;

/// After this time without a sound, a player on the mixer's own card is called silent. In seconds.
const LONG_SILENCE: f32 = 5.0;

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
    /// It has a clock of its own, and nothing has come from it yet.
    Never,
    /// It has a clock of its own, and nothing comes any more.
    Stopped,
    /// It sends, and its reserve isn't at the line yet.
    Filling,
    /// It sends and can be heard. A player on the mixer's own card is always in this state, also when its cable is out: the
    /// card then measures silence, and a break in the music looks the same.
    Playing,
}

impl State {
    pub(crate) const ALL: [State; 6] =
        [State::Unknown, State::NoInput, State::Never, State::Stopped, State::Filling, State::Playing];
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seen {
    pub state: State,
    /// Whether it comes through the inputs of the mixer's own card.
    pub on_card: bool,
    /// For how many seconds it has been silent, below -60 dB.
    pub quiet: f32,
    /// Frames in reserve, and how many there should be. Both are 0 for a player on the mixer's own card.
    pub reserve: f32,
    pub line: u32,
    /// How much faster than the card of the mixer its clock is, in millionths.
    pub ppm: f32,
    /// How often its sound came to an end.
    pub stops: u64,
}

/// Everything at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub card: Card,
    pub outs: u32,
    /// Player A and player B.
    pub players: [Seen; 2],
    /// The peak of inputs 1 to 4: A left, A right, B left, B right. 1.0 is full volume. Nothing while the card isn't running,
    /// because the last numbers would look like sound.
    pub levels: Option<[f32; 4]>,
    /// How many numbers came in at full volume on each input. More than a few means that the card is turned up too far.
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
        let names = [("A", "1 and 2", "B"), ("B", "3 and 4", "A")];
        for (seen, (name, inputs, other)) in self.players.iter().zip(names) {
            match seen.state {
                State::NoInput => {
                    lines.push(format!("This sound card has no inputs {inputs}. Player {name} can't be heard."))
                }
                State::Never => lines.push(format!("Player {name} hasn't come yet.")),
                State::Stopped => {
                    lines.push(format!("Player {name} sends nothing any more. Player {other} isn't touched by it."))
                }
                State::Filling => lines.push(format!("Player {name} is coming.")),
                State::Playing if seen.on_card && seen.quiet >= LONG_SILENCE => lines.push(format!(
                    "Nothing comes in on inputs {inputs} (player {name}). It can be a pause, a cable, a knob or a player that \
                     is off. The sound card can't tell them apart."
                )),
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
            State::Never => "not yet",
            State::Stopped => "stopped",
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
