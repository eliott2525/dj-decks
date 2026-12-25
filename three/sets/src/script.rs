//! The life of a player in the language of `deck-play`, and the same as a list for the calculated deck. `engine/play/README.md`
//! ("Scripts") says what each word does, and `engine/play/src/script.rs` reads them.
//!
//! Times count from the start of the life. Every number is written so that the same number is read again, down to its last
//! bit.

use crate::plan::{Do, Life, Song};
use deck_core::{BEATS_MAX, BEATS_MIN, BEND_MAX, Press, TEMPO_MAX};
use deck_live::Nanos;
use std::fmt::Write as _;

/// A script can load this many other songs.
pub const MOST_SONGS: usize = 20;
/// A hand that the end interrupts lets go this long before.
const HANDS_OFF: Nanos = 20_000_000;
/// The longest turn there and back, in milliseconds of music, and how often in one second.
const WIDEST: f64 = 60_000.0;
const QUICKEST: f64 = 100.0;

/// What the player program does with a line of its script.
#[derive(Debug, Clone)]
pub enum Action {
    /// A place in the songs of the plan.
    Load(usize),
    Press(Press),
    /// A hand on top of the wheel.
    Scratch(Turns),
    /// A hand on the edge of the wheel.
    Edge(Turns),
}

/// A hand that goes there and back again and again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turns {
    pub lasts: Nanos,
    /// How far it goes, in seconds of music.
    pub width: f64,
    /// How often it goes there and back, in one second.
    pub times: f64,
}

impl Turns {
    /// Where the hand is after this time, in seconds of music. The same calculation as in the player.
    pub fn at(&self, after: Nanos) -> f64 {
        let turns = after.min(self.lasts) as f64 / 1e9 * self.times;
        self.width * 0.5 * (1.0 - (std::f64::consts::TAU * turns.fract()).cos())
    }
}

/// A line of the script, with its time since the start of the life.
#[derive(Debug, Clone)]
pub struct Line {
    pub at: Nanos,
    pub action: Action,
}

fn nanos(seconds: f64) -> Nanos {
    (seconds * 1e9).round() as Nanos
}

/// How long a life lasts.
pub fn length(life: &Life) -> Nanos {
    nanos(life.until - life.at)
}

/// The life as the player program understands it after it has read what [`write`] gave.
pub fn lines(life: &Life) -> Vec<Line> {
    // The track follows a hand for a moment after it lets go.
    let hands_off = length(life).saturating_sub(HANDS_OFF);
    let mut lines: Vec<Line> = life
        .steps
        .iter()
        .map(|step| {
            let at = nanos(step.at - life.at);
            let turns = |seconds: f64, width: f64, times: f64| Turns {
                lasts: nanos(seconds).min(hands_off.saturating_sub(at)),
                width: width / 1000.0,
                times,
            };
            let action = match step.what {
                Do::Load(song) => Action::Load(song),
                Do::Scratch(seconds, width, times) => Action::Scratch(turns(seconds, width, times)),
                Do::Edge(seconds, width, times) => Action::Edge(turns(seconds, width, times)),
                Do::Play => Action::Press(Press::Play),
                Do::CueDown => Action::Press(Press::CueDown),
                Do::CueUp => Action::Press(Press::CueUp),
                Do::LoopIn => Action::Press(Press::LoopIn),
                Do::LoopOut => Action::Press(Press::LoopOut),
                Do::LoopExit => Action::Press(Press::LoopExit),
                Do::LoopHalve => Action::Press(Press::LoopHalve),
                Do::LoopDouble => Action::Press(Press::LoopDouble),
                Do::Loop(beats) => Action::Press(Press::LoopBeats(beats)),
                Do::Jump(beats) => Action::Press(Press::Jump(beats)),
                Do::Tempo(percent) => Action::Press(Press::Tempo(percent / 100.0)),
                Do::Bend(percent) => Action::Press(Press::Bend(percent / 100.0)),
                Do::Quantize(on) => Action::Press(Press::Quantize(on)),
                Do::KeyLock(on) => Action::Press(Press::KeyLock(on)),
                Do::Slip(on) => Action::Press(Press::Slip(on)),
            };
            Line { at, action }
        })
        .collect();
    lines.sort_by_key(|line| line.at);
    lines
}

/// The script. The error says which step the player program would refuse, and why.
pub fn write(life: &Life, songs: &[Song]) -> Result<String, String> {
    let mut text = String::new();
    let mut loaded: Vec<usize> = Vec::new();
    // Until when the top and the edge of the wheel are in use.
    let mut busy = [0; 2];
    let mut before = life.at;
    let switch = |on: bool| if on { "on" } else { "off" };
    for step in &life.steps {
        let wrong = |why: &str| Err(format!("at {} s, {:?}: {why}", step.at, step.what));
        if !(life.at..=life.until).contains(&step.at) {
            return wrong("this is outside of the life");
        }
        if step.at < before {
            return wrong("the step before is later");
        }
        before = step.at;
        let words = match step.what {
            Do::Load(song) => {
                let Some(name) = songs.get(song).map(|song| &song.name) else {
                    return wrong("there is no such song");
                };
                if !loaded.contains(&song) {
                    loaded.push(song);
                }
                if loaded.len() > MOST_SONGS {
                    return wrong(&format!("a script can load at most {MOST_SONGS} other songs"));
                }
                format!("load {name}")
            }
            Do::Play => "play".into(),
            Do::CueDown => "cue-down".into(),
            Do::CueUp => "cue-up".into(),
            Do::LoopIn => "loop-in".into(),
            Do::LoopOut => "loop-out".into(),
            Do::LoopExit => "loop-exit".into(),
            Do::LoopHalve => "halve".into(),
            Do::LoopDouble => "double".into(),
            Do::Loop(beats) if (BEATS_MIN..=BEATS_MAX).contains(&beats) => format!("loop {beats}"),
            Do::Jump(beats) if (BEATS_MIN..=BEATS_MAX).contains(&beats.abs()) => format!("jump {beats}"),
            Do::Tempo(percent) if percent.abs() <= TEMPO_MAX * 100.0 => format!("tempo {percent}"),
            Do::Bend(percent) if percent.abs() <= BEND_MAX * 100.0 => format!("bend {percent}"),
            Do::Loop(_) | Do::Jump(_) => return wrong("only 1/32 to 64 beats are possible"),
            Do::Tempo(_) | Do::Bend(_) => return wrong("only -16 to 16 percent are possible"),
            Do::Quantize(on) => format!("quantize {}", switch(on)),
            Do::KeyLock(on) => format!("key-lock {}", switch(on)),
            Do::Slip(on) => format!("slip {}", switch(on)),
            Do::Scratch(seconds, width, times) | Do::Edge(seconds, width, times) => {
                let (word, busy) = match step.what {
                    Do::Scratch(..) => ("scratch", &mut busy[0]),
                    _ => ("edge", &mut busy[1]),
                };
                if seconds < 0.001 || !(0.0..=WIDEST).contains(&width) || !(0.0..=QUICKEST).contains(&times) {
                    return wrong("no hand does that");
                }
                let at = nanos(step.at - life.at);
                if at < *busy {
                    return wrong("the hand before is still there, and there is only one");
                }
                *busy = at + nanos(seconds);
                format!("{word} {seconds} {width} {times}")
            }
        };
        let _ = writeln!(text, "{} {words}", step.at - life.at);
    }
    let _ = writeln!(text, "{} end", life.until - life.at);
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::Step;
    use mixer_core::Channel;

    fn life(steps: &[(f64, Do)]) -> Life {
        let steps = steps.iter().map(|&(at, what)| Step { at, what }).collect();
        Life { at: 10.1, until: 73.3, first: 0, steps }
    }

    fn songs(count: usize) -> Vec<Song> {
        let song = |n| Song {
            name: format!("song {n:02}"),
            seed: n as u64,
            bpm: 120.0,
            first: 0.0,
            seconds: 9.0,
            on: Channel::A,
        };
        (0..count).map(song).collect()
    }

    #[test]
    fn numbers_are_read_again_as_they_were() {
        let life = life(&[(12.3, Do::Tempo(0.1 + 0.2)), (20.0, Do::Jump(-1.0 / 3.0)), (30.7, Do::Load(1))]);
        let text = write(&life, &songs(2)).unwrap();
        let lines: Vec<Vec<&str>> = text.lines().map(|line| line.splitn(3, ' ').collect()).collect();
        for (line, step) in lines.iter().zip(&life.steps) {
            assert_eq!(line[0].parse::<f64>().unwrap().to_bits(), (step.at - life.at).to_bits());
        }
        assert_eq!(lines[0][2].parse::<f64>().unwrap().to_bits(), (0.1_f64 + 0.2).to_bits());
        assert_eq!(lines[1][2].parse::<f64>().unwrap().to_bits(), (-1.0_f64 / 3.0).to_bits());
        assert_eq!((lines[2][1], lines[2][2], lines[3][1]), ("load", "song 01", "end"));
    }

    #[test]
    fn what_the_player_would_refuse_is_refused_here() {
        let songs = songs(30);
        for (steps, why) in [
            (vec![(9.0, Do::Play)], "outside"),
            (vec![(12.0, Do::Play), (11.0, Do::Play)], "later"),
            (vec![(12.0, Do::Tempo(17.0))], "percent"),
            (vec![(12.0, Do::Loop(65.0))], "beats"),
            (vec![(12.0, Do::Load(30))], "no such song"),
            (vec![(12.0, Do::Scratch(2.0, 100.0, 2.0)), (13.0, Do::Scratch(1.0, 100.0, 2.0))], "only one"),
            ((0..21).map(|n| (12.0 + n as f64, Do::Load(n))).collect(), "at most 20"),
        ] {
            let said = write(&life(&steps), &songs).unwrap_err();
            assert!(said.contains(why), "{said}");
        }
        // The top and the edge are two places, and twenty songs are allowed.
        let both = [(12.0, Do::Scratch(2.0, 100.0, 2.0)), (13.0, Do::Edge(1.0, 100.0, 2.0))];
        assert!(write(&life(&both), &songs).is_ok());
        let twenty: Vec<_> = (0..40).map(|n| (12.0 + n as f64, Do::Load(n % 20))).collect();
        assert!(write(&life(&twenty), &songs).is_ok());
    }

    #[test]
    fn a_hand_lets_go_before_the_end() {
        let lines = lines(&life(&[(70.0, Do::Scratch(9.0, 100.0, 2.0))]));
        let Action::Scratch(turns) = &lines[0].action else { panic!("{lines:?}") };
        assert_eq!(lines[0].at + turns.lasts, length(&life(&[])) - HANDS_OFF);
    }
}
