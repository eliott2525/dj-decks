//! What we know about a track, and how good an answer of the beat finder is.
//!
//! What is known can also be in a text file next to a sound file, `Song.wav.truth.txt`. Each line is a word and a
//! number:
//!
//! ```text
//! steady 124.5
//! exact 0
//! beat 0.35
//! kick 0.35
//! bar 0.35
//! ```
#![allow(dead_code)]

use beat_finder::{Bar, Found};
use std::fmt::Write;

/// The window warns below this.
pub const SURE: f64 = 0.8;
/// The grid may be this far from a kick, in ms.
pub const RIGHT_MS: f64 = 5.0;
pub const LATE_MS: f64 = 10.0;

/// What is known about a track. An empty list is something that nobody knows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Truth {
    /// The tempo of the one grid that fits from the first beat to the last. `None` when there is no such grid: people
    /// without a click, another tempo on the way, or a cut that moves the beats. Then a doubt or no answer is right.
    pub steady: Option<f64>,
    /// The times of the beats, in seconds.
    pub beats: Vec<f64>,
    /// How exact these times are, in ms. 0 when a computer placed them, about 40 when people tapped them.
    pub exact: f64,
    /// The very starts of the kicks and snares that lie on a beat, to 1 ms. Only with these can we judge whether the
    /// grid is on the kick. Leave it empty when the drums aren't known that well.
    pub kicks: Vec<f64>,
    /// The first beat of each bar.
    pub bars: Vec<f64>,
}

/// How good the grid is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Grade {
    /// Each kick is less than 5 ms from the grid. Without kicks: the beats are as close as they are known.
    Right,
    /// Less than 10 ms.
    Late,
    /// Only the tempo is known, and it is right within 3%, or its half or double is. This says nothing about the kicks.
    TempoOnly,
    Wrong(Fault),
    /// No answer, but there is a steady tempo.
    Nothing,
    /// No answer, or one with a doubt, for a track without one steady grid.
    Refused,
}

/// What is wrong with a grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fault {
    /// The right tempo, and the lines lie halfway between the beats.
    HalfBeat,
    /// The right tempo, and the lines lie somewhere else.
    Place,
    /// Another tempo, and not half or twice as fast.
    Tempo,
    /// There is no steady grid, and the answer has no doubt.
    NotSteady,
}

/// What we say about the first beat of the bar. Only when the grid is right or late.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum First {
    SureRight,
    SureWrong,
    UnsureRight,
    UnsureWrong,
    /// No strong lines, or nobody knows the bars.
    Silent,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Verdict {
    pub grade: Grade,
    pub sure: bool,
    /// The worst distance from a kick, or the middle one from the beats when no kicks are known. In ms.
    pub off_ms: f64,
    pub first: First,
}

impl Truth {
    pub fn judge(&self, found: Option<&Found>) -> Verdict {
        let sure = found.is_some_and(|f| f.sure >= SURE);
        let verdict = |grade, off_ms| Verdict { grade, sure, off_ms, first: First::Silent };
        let Some(bpm) = self.steady else {
            return verdict(if sure { Grade::Wrong(Fault::NotSteady) } else { Grade::Refused }, f64::NAN);
        };
        let Some(found) = found else { return verdict(Grade::Nothing, f64::NAN) };

        // Half and twice as fast is the same grid for a dancer.
        let times = [1.0, 2.0, 0.5].into_iter().find(|x| (found.bpm / (bpm * x) - 1.0).abs() < 0.03);
        let Some(times) = times else { return verdict(Grade::Wrong(Fault::Tempo), f64::NAN) };
        if self.beats.is_empty() && self.kicks.is_empty() {
            return verdict(Grade::TempoOnly, f64::NAN);
        }
        let gap = 60.0 / found.bpm;
        // How far a time is from the nearest line, in ms.
        let off = |time: &f64| {
            let line = ((time - found.first) / gap).round();
            (found.first + line * gap - time) * 1000.0
        };
        // At half the tempo, only every second beat has a line. Which ones, the finder can't know.
        // Lines exactly halfway between two beats are as far from both, and then both count. The last number is for rounding.
        let near = |time: &&f64| times > 0.75 || off(time).abs() <= 250.0 * gap + 1e-6;
        let all: Vec<f64> = self.beats.iter().filter(near).map(off).collect();
        let kicks: Vec<f64> = self.kicks.iter().filter(near).map(off).collect();
        // Only a few beats are known, and none of them has a line.
        if all.is_empty() && kicks.is_empty() {
            return verdict(Grade::TempoOnly, f64::NAN);
        }
        let far = |list: &[f64]| list.iter().fold(0.0_f64, |a, b| if b.abs() > a.abs() { *b } else { a });
        let middle = |list: &[f64]| {
            let mut list: Vec<f64> = list.iter().map(|x| x.abs()).collect();
            list.sort_by(f64::total_cmp);
            list.get(list.len() / 2).copied().unwrap_or(f64::NAN)
        };
        let (off_ms, right, late) = if kicks.is_empty() {
            // Both ends too, so that a tempo that is only nearly right counts as wrong.
            let end = (all.len() / 8).max(1);
            let parts = [&all[..], &all[..end.min(all.len())], &all[all.len().saturating_sub(end)..]];
            let worst = parts.iter().map(|p| middle(p)).fold(0.0, f64::max);
            (worst, worst < self.exact + RIGHT_MS, worst < self.exact + LATE_MS)
        } else {
            // With exact beats, the last one of the track shows a tempo that is nearly right.
            let last = if self.exact == 0.0 { all.last().copied() } else { None };
            let worst = far(&kicks.iter().copied().chain(last).collect::<Vec<f64>>());
            (worst, worst.abs() < RIGHT_MS, worst.abs() < LATE_MS)
        };
        if !late {
            let beats = if all.is_empty() { &kicks } else { &all };
            let part = middle(beats) / (1000.0 * gap);
            let half = (found.bpm / (bpm * times) - 1.0).abs() < 0.001 && part > 0.4;
            let fault = if half { Fault::HalfBeat } else { Fault::Place };
            return verdict(Grade::Wrong(fault), off_ms);
        }
        // The bars that begin on a strong line. When the count moves on the way, no grid has them all, and only a doubt is
        // right. At half the tempo, a bar has two of our beats.
        let bar = if times < 0.75 { 2.0 } else { 4.0 };
        let strong = |time: &&f64| {
            let beats = ((*time - found.first) / gap).rem_euclid(bar);
            beats.min(bar - beats) < 0.25
        };
        let part = self.bars.iter().filter(strong).count() as f64 / self.bars.len().max(1) as f64;
        let first = match found.bar {
            _ if self.bars.is_empty() => First::Silent,
            Bar::Sure if part > 0.9 => First::SureRight,
            Bar::Sure => First::SureWrong,
            Bar::Unsure if part > 0.5 => First::UnsureRight,
            Bar::Unsure => First::UnsureWrong,
            Bar::Unknown | Bar::Other(_) => First::Silent,
        };
        Verdict { grade: if right { Grade::Right } else { Grade::Late }, sure, off_ms, first }
    }

    /// Reads the text next to a sound file.
    pub fn parse(text: &str) -> Result<Truth, String> {
        let mut truth = Truth::default();
        for (i, line) in text.lines().map(str::trim).enumerate().filter(|(_, l)| !l.is_empty() && !l.starts_with('#')) {
            let wrong = || format!("line {}: {line}", i + 1);
            let (word, number) = line.split_once(' ').ok_or_else(wrong)?;
            let number: f64 = number.trim().parse().map_err(|_| wrong())?;
            match word {
                "steady" => truth.steady = Some(number),
                "exact" => truth.exact = number,
                "beat" => truth.beats.push(number),
                "kick" => truth.kicks.push(number),
                "bar" => truth.bars.push(number),
                _ => return Err(wrong()),
            }
        }
        Ok(truth)
    }

    pub fn write(&self) -> String {
        let mut text = String::new();
        if let Some(bpm) = self.steady {
            writeln!(text, "steady {bpm}").unwrap();
        }
        writeln!(text, "exact {}", self.exact).unwrap();
        for (word, list) in [("beat", &self.beats), ("kick", &self.kicks), ("bar", &self.bars)] {
            for time in list {
                writeln!(text, "{word} {time:.6}").unwrap();
            }
        }
        text
    }
}
