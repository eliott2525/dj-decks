//! Compares a deck with the reference deck: every output frame, and the status after every block.

use super::Reference;
use deck_bench::run::Recording;
use deck_core::{Frame, Loop, Status};
use std::collections::HashMap;

/// What the reference deck did, and how close another deck must come.
pub struct Right {
    sound: Vec<Frame>,
    tolerance: Vec<f32>,
    statuses: HashMap<u64, Status>,
    /// Nobody can judge what comes from this output frame on, and why (see [`Reference::unsure`]).
    pub until: u64,
    pub why: Option<&'static str>,
    /// How many of the frames before that have a sound that can be compared (see [`Reference::tolerance`]).
    pub known: u64,
}

impl Right {
    pub fn new(deck: &Reference, recording: Recording) -> Right {
        let frames = recording.sound.len() as u64;
        let (why, until) = deck.unsure().map_or((None, frames), |(why, at)| (Some(why), at.min(frames)));
        let tolerance: Vec<f32> = (0..until).map(|n| deck.tolerance(n)).collect();
        // An empty block after a card change is on the same output frame as the block before that change.
        let blocks = recording.blocks.iter().filter(|block| block.frames > 0);
        Right {
            known: tolerance.iter().filter(|most| most.is_finite()).count() as u64,
            tolerance,
            statuses: blocks.map(|block| (block.status.frame, block.status)).collect(),
            sound: recording.sound,
            until,
            why,
        }
    }

    /// `whole` says that every position is a whole frame, so the smallest difference counts.
    pub fn check(&self, got: &Recording, whole: bool) -> Result<(), String> {
        let sound = self.status_wrong(got, whole).into_iter().chain(self.sound_wrong(got));
        // The first thing that goes wrong tells more than what follows from it.
        sound.min_by_key(|wrong| wrong.0).map_or(Ok(()), |wrong| Err(wrong.1))
    }

    fn sound_wrong(&self, got: &Recording) -> Option<(u64, String)> {
        let frames = got.sound.iter().zip(&self.sound).zip(&self.tolerance).enumerate();
        for (n, ((got, wanted), most)) in frames {
            let far = (0..2).map(|side| (got[side] - wanted[side]).abs()).fold(0.0, f32::max);
            // A bad value is never close.
            if far > *most || got.iter().any(|side| !side.is_finite()) {
                let wrong =
                    format!("output frame {n} is {got:?} instead of {wanted:?}, {far:e} apart and not {most:e}");
                return Some((n as u64, wrong));
            }
        }
        None
    }

    fn status_wrong(&self, got: &Recording, whole: bool) -> Option<(u64, String)> {
        for block in got.blocks.iter().filter(|block| block.frames > 0 && block.status.frame < self.until) {
            let got = block.status;
            // The reference may have been cut into other blocks.
            let Some(wanted) = self.statuses.get(&got.frame) else { continue };
            if !same(got, *wanted, whole) {
                return Some((got.frame, format!("the status is {got:?} instead of {wanted:?}")));
            }
        }
        None
    }
}

fn same(got: Status, wanted: Status, whole: bool) -> bool {
    let most = if whole { 0.0 } else { 1e-3 };
    let position = (got.position - wanted.position).abs() <= most;
    // The length and the speed are sums of fractions, so their last digits can differ.
    let looping = match (got.looping, wanted.looping) {
        (Some(Loop { start: a, length: x }), Some(Loop { start: b, length: y })) => a == b && (x - y).abs() < 1e-6,
        (got, wanted) => got == wanted,
    };
    let speed = (got.speed - wanted.speed).abs() < 1e-9;
    let rest = Status { position: wanted.position, looping: wanted.looping, speed: wanted.speed, ..got };
    position && looping && speed && rest == wanted
}
