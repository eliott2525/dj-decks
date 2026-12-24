//! Where each echo is and how loud, and what happens while its time changes.

use super::curve::{answer, point};
use super::{frames, open_with, through};
use crate::Mix;
use mixer_core::{Control, Frame, Move, SILENCE};

/// One echo of a single impulse.
#[derive(Debug, Clone)]
pub struct Echo {
    /// Its first frame that isn't 0, counted from the impulse. `None` when there is nothing.
    pub frame: Option<usize>,
    /// Everything from this echo to the next one.
    pub sound: Vec<f64>,
    rate: u32,
}

impl Echo {
    /// How loud it is at one frequency, against the sound that went in, in dB.
    pub fn db(&self, hz: f64) -> f64 {
        point(&self.sound, hz, self.rate).db()
    }
}

/// The first `count` echoes, when one is expected every `gap` frames. The echo may come `early` frames before its time and is
/// still found.
pub fn echoes(mix: &mut impl Mix, places: &[(Control, f64)], gap: usize, count: usize, early: usize) -> Vec<Echo> {
    let rate = mix.rate();
    let sound = answer(mix, places, ((count + 1) * gap) as f64 / f64::from(rate));
    (1..=count)
        .map(|k| {
            let start = k * gap - early;
            let piece = &sound[start..(start + gap).min(sound.len())];
            let first = piece.iter().position(|x| *x != 0.0);
            Echo { frame: first.map(|i| start + i), sound: piece.to_vec(), rate }
        })
        .collect()
}

/// How loud the pass with this time is at each moment, for a time that is about to change. It sends an impulse every `every`
/// frames and reads the frame at which each one must come out. Gives the moments in frames and the volumes.
///
/// Only the first pass is wanted, so `seconds` ends before the second one. The impulses ring a little in the filters of the
/// echo, so a volume is good to about 5%.
pub fn passes(mix: &mut impl Mix, moves: &[Move], every: usize, gap: usize, seconds: f64) -> Vec<(usize, f64)> {
    let mut sound: Vec<Frame> = vec![SILENCE; frames(seconds, mix.rate())];
    for x in sound.iter_mut().step_by(every) {
        *x = [0.25; 2];
    }
    let out = through(mix, moves, &sound).room;
    (gap..out.len()).step_by(every).map(|at| (at, f64::from(out[at][0]) / 0.25)).collect()
}

/// How long ago the sound went in that comes out at a moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Late {
    /// The first frame of the piece that was looked at.
    pub at: usize,
    /// The time in frames that fits best.
    pub gap: usize,
    /// How well it fits: 1 is the same sound.
    pub like: f64,
}

/// Compares each piece of `out` with the noise that went in, at each time in `gaps`. A time that glides shows times in between
/// the old and the new one. A blend never does.
pub fn how_late(input: &[Frame], out: &[Frame], gaps: std::ops::Range<usize>, piece: usize) -> Vec<Late> {
    let mono = |s: &[Frame]| -> Vec<f64> { s.iter().map(|x| f64::from(x[0])).collect() };
    let (input, out) = (mono(input), mono(out));
    let energy = |s: &[f64]| s.iter().map(|x| x * x).sum::<f64>();
    (gaps.end..out.len().saturating_sub(piece))
        .step_by(piece)
        .map(|at| {
            let heard = &out[at..at + piece];
            let mut best = Late { at, gap: 0, like: f64::NEG_INFINITY };
            for gap in gaps.clone() {
                let sent = &input[at - gap..at - gap + piece];
                let same: f64 = heard.iter().zip(sent).map(|(a, b)| a * b).sum();
                let like = same / (energy(heard) * energy(sent)).sqrt();
                if like > best.like {
                    best = Late { at, gap, like };
                }
            }
            best
        })
        .collect()
}

/// Channel A in the echo, with nothing but the echo in the room.
pub fn wet() -> Vec<Move> {
    open_with(&[(Control::Echo(mixer_core::Channel::A), 1.0), (Control::EchoAmount, 1.0)])
}
