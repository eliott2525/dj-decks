//! The person at the table: what they are asked, and what they answer.

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// A socket that a cable starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Socket {
    /// `PLAYBACK OUTPUTS A`, left and right: outputs 1 and 2. And `B`: 3 and 4. Counted from 1.
    Out(usize),
    /// The two sides of `PHONES`: 0 is left.
    Phones(usize),
    /// `MAIN OUT`, left and right: outputs 1 and 2, and what goes into the inputs when `MIX` lets it through.
    Main(usize),
    /// A player and its side, both counted from 0.
    Player(usize, usize),
}

/// A wire of a cable, from a socket to an input of the card. Counted from 1.
pub type Wire = (Socket, usize);

/// All that may ever be plugged into the card, besides its supply and its USB cable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cables {
    None,
    /// The first cable from `PLAYBACK OUTPUTS A` to inputs 1 and 2.
    Room,
    /// The same, to inputs 3 and 4.
    RoomHigh,
    /// The first cable from `PLAYBACK OUTPUTS B` to 1 and 2, the second one from `PHONES` to 3 and 4.
    BackAndPhones,
    /// The first cable from `PLAYBACK OUTPUTS A` to 1 and 2, the second one from `PHONES` to 3 and 4.
    RoomAndPhones,
    /// One player, or both, and nothing in any output.
    PlayerA,
    PlayerB,
    Players,
}

impl Cables {
    pub fn wires(self) -> Vec<Wire> {
        use Socket::{Out, Phones, Player};
        match self {
            Cables::None => vec![],
            Cables::Room => vec![(Out(1), 1), (Out(2), 2)],
            Cables::RoomHigh => vec![(Out(1), 3), (Out(2), 4)],
            Cables::BackAndPhones => vec![(Out(3), 1), (Out(4), 2), (Phones(0), 3), (Phones(1), 4)],
            Cables::RoomAndPhones => vec![(Out(1), 1), (Out(2), 2), (Phones(0), 3), (Phones(1), 4)],
            Cables::PlayerA => vec![(Player(0, 0), 1), (Player(0, 1), 2)],
            Cables::PlayerB => vec![(Player(1, 0), 3), (Player(1, 1), 4)],
            Cables::Players => [Cables::PlayerA.wires(), Cables::PlayerB.wires()].concat(),
        }
    }

    fn says(self) -> &'static str {
        match self {
            Cables::None => "Nothing in any input, nothing in any output, and nothing in PHONES.",
            Cables::Room => {
                "Cable 1 goes from PLAYBACK OUTPUTS A to INPUT 1 and 2. White is left: A left to INPUT 1, A right to INPUT 2. \
                 Not from MAIN OUT, which looks alike and also plays what goes into the inputs. Nothing else is plugged in, and nothing in PHONES."
            }
            Cables::RoomHigh => {
                "Only at the inputs, move the two plugs of cable 1: from INPUT 1 to INPUT 3, and from INPUT 2 to INPUT 4."
            }
            Cables::BackAndPhones => {
                "Cable 1 goes from PLAYBACK OUTPUTS B to INPUT 1 and 2: B left to 1, B right to 2. Cable 2 goes from PHONES to \
                 INPUT 3 and 4: left to 3, right to 4. This is the only thing that ever goes into PHONES here."
            }
            Cables::RoomAndPhones => {
                "Cable 1 goes from PLAYBACK OUTPUTS A to INPUT 1 and 2: A left to 1, A right to 2. Not from MAIN OUT. Cable 2 stays: from PHONES to \
                 INPUT 3 and 4."
            }
            Cables::PlayerA => {
                "Take both cables out of the outputs and out of PHONES. Player A goes into INPUT 1 (left) and 2 (right). \
                 Nothing is in any output, and nothing in PHONES."
            }
            Cables::PlayerB => {
                "Take player A out. The other player goes into INPUT 3 (left) and 4 (right). Nothing is in any output, and \
                 nothing in PHONES."
            }
            Cables::Players => {
                "Both players: A in INPUT 1 and 2, the other one in INPUT 3 and 4. Nothing is in any output, and nothing in \
                 PHONES."
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Monitor {
    A,
    B,
}

/// Where the knob `MIX` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mix {
    /// At its end marked PB.
    Playback,
    Middle,
    /// At its other end, marked IN.
    Input,
}

/// Where the knob `PHONES` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Knob {
    Lowest,
    Middle,
}

/// How everything has to stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setup {
    pub cables: Cables,
    pub monitor: Monitor,
    pub mix: Mix,
    pub phones: Knob,
}

impl Setup {
    /// As it is at the beginning, and after every stop.
    pub const REST: Setup =
        Setup { cables: Cables::None, monitor: Monitor::B, mix: Mix::Playback, phones: Knob::Lowest };

    /// What a hand has to do. Without a `before`, everything is said.
    pub fn says(&self, before: Option<Setup>) -> Vec<String> {
        let new = |same: fn(&Setup) -> String| before.is_none_or(|b| same(&b) != same(self));
        let mut lines = Vec::new();
        // First what makes it quieter.
        let phones = new(|s| format!("{:?}", s.phones));
        if phones && self.phones == Knob::Lowest {
            lines.push("Turn PHONES to its lowest end.".to_string());
        }
        if new(|s| format!("{:?}", s.cables)) {
            lines.push(self.cables.says().into());
        }
        if new(|s| format!("{:?}", s.monitor)) {
            lines.push(match self.monitor {
                Monitor::A => "Put the switch MONITOR on A (not pressed). Only for this check.".into(),
                Monitor::B => "Put the switch MONITOR on B (pressed).".into(),
            });
        }
        if new(|s| format!("{:?}", s.mix)) {
            lines.push(match self.mix {
                Mix::Playback => "Turn MIX to its end marked PB, until it stops.".into(),
                Mix::Middle => "Turn MIX to its middle.".into(),
                Mix::Input => "Turn MIX to its end marked IN, until it stops.".into(),
            });
        }
        if phones && self.phones == Knob::Middle {
            lines.push(
                "Turn PHONES from its lowest end to its middle. That is for a cable, and never for ears.".to_string(),
            );
        }
        lines
    }
}

/// Something that only an eye can see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eye {
    Phantom,
    PhantomLamp,
    Line,
    Pad,
    Mono,
    Mix,
    Monitor,
    Gain,
    Phones,
    Chargers,
    SourceVolume,
}

/// What to pull out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pull {
    Usb,
    Supply,
    Both,
}

/// What the person has to do before the answer. The words are for a person. This is for a pretended one, and for the log.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Does {
    /// Nothing that can sound is plugged in anywhere.
    Safe,
    Set(Setup),
    Look(Eye),
    /// Presses Enter, and the sound begins.
    Start,
    /// Says whether there is a player for checks 7 to 10.
    HasPlayer(usize),
    /// Plays a note on the players, in dB below the loudest: for each player, left and right. All others are silent.
    Notes([[Option<f64>; 2]; 2]),
    /// Turns MIX slowly to its end marked IN while the note plays, and leaves it there. `again`: it is there already, and goes
    /// to PB and back.
    TurnMix {
        again: bool,
    },
    /// Pulls the cable of this player out of the card and puts it back, so many times.
    PullPlayer(usize, usize),
    SwitchOff(usize),
    SwitchOn(usize),
    PullOut(Pull),
    PutBack(Pull),
}

/// What came from the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Line(String),
    /// Nobody can answer any more.
    Closed,
}

pub trait Person {
    /// Something to read. Nothing is expected.
    fn say(&mut self, text: &str);

    /// A question. Everything that was typed before it doesn't count.
    fn ask(&mut self, text: &str, does: &Does);

    /// What they answered, if they did. It never waits.
    fn answer(&mut self) -> Option<Answer>;
}

/// A real person at a keyboard.
pub struct Terminal {
    lines: Receiver<String>,
}

/// Whether this line ends everything, whenever it is typed.
pub fn is_stop(line: &str) -> bool {
    ["stop", "quit"].contains(&line.trim().to_lowercase().as_str())
}

impl Terminal {
    /// The word `stop` sets `stop` at once, and doesn't wait for a question: a sound may be playing.
    pub fn new(stop: Arc<AtomicBool>) -> Self {
        Self::with(std::io::stdin(), stop)
    }

    pub fn with(keys: impl Read + Send + 'static, stop: Arc<AtomicBool>) -> Self {
        let (to, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(keys).lines().map_while(Result::ok) {
                if is_stop(&line) {
                    stop.store(true, Ordering::Release);
                }
                if to.send(line).is_err() {
                    break;
                }
            }
        });
        Self { lines }
    }
}

fn print(text: &str) {
    let mut out = std::io::stdout().lock();
    // When nobody reads it any more, the checks still end in an orderly way.
    let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
}

impl Person for Terminal {
    fn say(&mut self, text: &str) {
        print(&format!("{text}\n"));
    }

    fn ask(&mut self, text: &str, _: &Does) {
        while self.lines.try_recv().is_ok() {}
        print(&format!("{text}\n> "));
    }

    fn answer(&mut self) -> Option<Answer> {
        match self.lines.try_recv() {
            Ok(line) => Some(Answer::Line(line.trim().to_string())),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Answer::Closed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn stop_is_heard_without_a_question_and_other_words_are_not_a_stop() {
        for (typed, stops) in
            [("stop\n", true), ("\n yes\n  Stop \n", true), ("QUIT\n", true), ("no\n\nstopp\n", false)]
        {
            let stop = Arc::new(AtomicBool::new(false));
            let person = Terminal::with(typed.as_bytes(), stop.clone());
            // Nobody asks. The channel closes when everything was read.
            while person.lines.recv_timeout(Duration::from_secs(5)).is_ok() {}
            assert_eq!(stop.load(Ordering::Acquire), stops, "{typed:?}");
        }
    }
}
