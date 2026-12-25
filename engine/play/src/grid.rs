//! The beats that the deck gets, and who says so.

use crate::beats_file::{BAR, BeatsFile};
use serde_json::{Value, json};

/// Who says where the beats are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// `--bpm` or `--first`.
    Options,
    /// The track was made up, and so were its beats.
    MadeUp,
    /// The text file next to the track.
    BeatsFile,
    /// The library on a stick: the owner corrected them.
    Owner,
    /// The library on a stick: a program on the Mac found them.
    Program,
    /// `--beats find`: the player found them while the track played.
    Player,
}

/// A steady tempo.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    pub bpm: f64,
    /// The time of a beat, in seconds.
    pub first: f64,
    /// That beat is the first one of a bar of four. Otherwise nobody knows where the bars begin.
    pub bar: bool,
    pub from: Source,
    /// "beats", "bar", "decoder" or "disagreement".
    pub doubts: Vec<&'static str>,
}

impl Grid {
    pub fn made_up() -> Grid {
        Grid { bpm: 120.0, first: 0.0, bar: false, from: Source::MadeUp, doubts: Vec::new() }
    }

    pub fn json(&self) -> Value {
        let from = match self.from {
            Source::Options => "options",
            Source::MadeUp => "made_up",
            Source::BeatsFile => "beats_file",
            Source::Owner => "owner",
            Source::Program => "program",
            Source::Player => "player",
        };
        json!({"bpm": self.bpm, "first": self.first, "bar": self.bar, "from": from, "doubts": self.doubts})
    }

    /// For the owner: where the beats are, who says so, and what isn't sure.
    pub fn text(&self) -> String {
        let begins = if self.bar { "a bar begins at" } else { "a beat is at" };
        let from = match self.from {
            Source::Options => "from the options",
            Source::MadeUp => "made up with the track",
            Source::BeatsFile => "from the beats file",
            Source::Owner => "your correction",
            Source::Program => "found by the Mac",
            Source::Player => "found by the player",
        };
        let doubts: Vec<&str> = self
            .doubts
            .iter()
            .map(|doubt| match *doubt {
                "beats" => "the beats may be wrong",
                "bar" if self.bar => "the first beat of the bar may be wrong",
                "bar" => "the first beat of the bar isn't known",
                "decoder" => "another version of the program made them, so listen whether they are in time",
                _ => "two devices said different things, and you haven't chosen yet",
            })
            .collect();
        let doubts = if doubts.is_empty() { String::new() } else { format!(" ({})", doubts.join(". ")) };
        format!("{:.2} BPM, {begins} {:.3} s, {from}{doubts}", self.bpm, self.first)
    }

    /// Where a place of the track is: "bar 3.2" is the second beat of the third bar. Before the first bar they go
    /// on below 1. "beat 7" when nobody knows where the bars begin.
    pub fn count(&self, seconds: f64) -> String {
        // A place that is calculated can be a little before its beat.
        let beat = ((seconds - self.first) * self.bpm / 60.0 + 1e-6).floor();
        if self.bar {
            format!("bar {}.{}", (beat / BAR).floor() + 1.0, beat.rem_euclid(BAR) + 1.0)
        } else {
            format!("beat {}", beat + 1.0)
        }
    }
}

impl From<BeatsFile> for Grid {
    fn from(file: BeatsFile) -> Grid {
        let doubts = [(file.doubt_beats, "beats"), (file.doubt_bar, "bar")];
        Grid {
            bpm: file.bpm,
            first: file.first,
            bar: file.bar,
            from: Source::BeatsFile,
            doubts: doubts.into_iter().filter(|(yes, _)| *yes).map(|(_, name)| name).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_and_beats_are_counted_from_the_first_one() {
        let bars = Grid { bar: true, first: 0.5, from: Source::Owner, ..Grid::made_up() };
        let at = [-0.1, 0.0, 0.49, 0.5, 0.99, 1.0, 2.0, 2.5, 4.75];
        let counts = at.map(|seconds| bars.count(seconds));
        let wanted = ["0.3", "0.4", "0.4", "1.1", "1.1", "1.2", "1.4", "2.1", "3.1"];
        assert_eq!(counts, wanted.map(|count| format!("bar {count}")));
        assert_eq!(Grid { bar: false, ..bars }.count(2.5), "beat 5");
    }

    #[test]
    fn a_beats_file_keeps_its_bar_and_its_doubts() {
        let file = BeatsFile { bar: true, doubt_bar: true, ..BeatsFile::new(97.5, 0.2) };
        let grid = Grid::from(file);
        let wanted = json!({"bpm": 97.5, "first": 0.2, "bar": true, "from": "beats_file", "doubts": ["bar"]});
        assert_eq!(grid.json(), wanted);
        assert!(grid.text().contains("a bar begins at 0.200 s, from the beats file (the first beat of the bar may"));
    }
}
