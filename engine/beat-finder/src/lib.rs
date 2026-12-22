//! Finds the tempo and the beats of a track, without AI.
//!
//! It works in three steps:
//!
//! 1. [`loudness`]: how loud the low sounds, the drums and everything together are, for each millisecond.
//! 2. [`tempo`]: the few tempos that fit the rises of the whole track best.
//! 3. [`grid`]: for each of them, the grid with the most drums exactly on it. The best grid wins, if it is good enough.
#![forbid(unsafe_code)]

mod grid;
mod loudness;
mod tempo;

use deck_core::Track;
use grid::{Fit, Starts};
use loudness::Loudness;

/// The answer is always from here up to twice as fast. Dance music lies there. The same beats also fit half and twice the
/// tempo, so a track of 70 is reported as 140, and one of 190 as 95.
pub const SLOWEST: f64 = 90.0;

/// A steady tempo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    /// Beats per minute.
    pub bpm: f64,
    /// The time of a beat, in seconds.
    pub first: f64,
    /// How sure it is, from 0 to 1.
    pub sure: f64,
}

pub fn find(track: &Track) -> Option<Found> {
    look(track).0
}

#[doc(hidden)]
pub fn look(track: &Track) -> (Option<Found>, String) {
    let sound = Loudness::of(track);
    let starts = Starts::of(&sound);
    let total = starts.total();
    let mut all: Vec<(Fit, f64)> = Vec::new();
    for bpm in tempo::likely(&sound, SLOWEST, 2.0 * SLOWEST, 8) {
        let gap = 60.0 / bpm * sound.rate;
        for first in starts.places(gap) {
            if let Some(fit) = Fit::of(&starts, gap, first, total) {
                all.push((fit, bpm));
            }
        }
    }
    all.sort_by(|a, b| b.0.score.total_cmp(&a.0.score));
    let mut text = String::new();
    for (fit, _) in all.iter().take(3) {
        let parts = 8;
        let last = fit.near.last().map_or(1, |x| x.0 + 1);
        let part: Vec<String> = (0..parts)
            .map(|p| {
                let of = |l: &[(usize, grid::Hit)]| l.iter().filter(|x| x.0 * parts / last == p).count();
                format!("{:.0}", 100.0 * of(&fit.on) as f64 / of(&fit.near).max(1) as f64)
            })
            .collect();
        text += &format!(
            " | {:.3} {:.0}ms s{:.2} on{}/{} {}",
            60.0 / fit.line.gap * sound.rate,
            fit.line.first,
            fit.score,
            fit.on.len(),
            fit.near.len(),
            part.join(",")
        );
    }
    let found = all.first().map(|(fit, _)| Found {
        bpm: 60.0 / fit.line.gap * sound.rate,
        first: fit.line.first / sound.rate,
        sure: fit.on.len() as f64 / fit.near.len().max(1) as f64,
    });
    (found, text)
}
