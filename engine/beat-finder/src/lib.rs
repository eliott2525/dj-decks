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
    let sound = Loudness::of(track);
    let starts = Starts::of(&sound);
    let total = starts.total();
    let mut best: Option<Fit> = None;
    for bpm in tempo::likely(&sound, SLOWEST, 2.0 * SLOWEST, 8) {
        let gap = 60.0 / bpm * sound.rate;
        for first in starts.places(gap) {
            let fit = Fit::of(&starts, gap, first, total);
            if fit.as_ref().map_or(0.0, |f| f.score) > best.as_ref().map_or(0.0, |f| f.score) {
                best = fit;
            }
        }
    }
    let fit = best?;
    Some(Found {
        bpm: 60.0 / fit.line.gap * sound.rate,
        first: fit.line.first / sound.rate,
        sure: fit.on.len() as f64 / fit.near.len().max(1) as f64,
    })
}

#[doc(hidden)]
pub fn look(track: &Track) -> (Option<Found>, String) {
    (find(track), String::new())
}

#[doc(hidden)]
pub fn variants(track: &Track) -> Vec<(Found, Vec<f64>)> {
    let sound = Loudness::of(track);
    let starts = Starts::of(&sound);
    let high: Vec<f32> = sound.full.iter().zip(&sound.drums).map(|(f, d)| (f * f - d * d).max(0.0).sqrt()).collect();
    let highs = Starts::of_list(&high);
    let fulls = Starts::of_list(&sound.full);
    let total = starts.total();
    let mut all = Vec::new();
    for bpm in tempo::likely(&sound, SLOWEST, 2.0 * SLOWEST, 8) {
        let gap = 60.0 / bpm * sound.rate;
        for first in starts.places(gap) {
            let Some(fit) = Fit::of(&starts, gap, first, total) else { continue };
            let sum = |s: &Starts, p: i32| {
                let one = |n: usize| f64::from(s.near(fit.line.at(n), 6.0).map_or(0.0, |h| h.strength)).powi(p);
                fit.on.iter().map(|(n, _)| one(*n)).sum::<f64>()
            };
            let full = fit.score / (fit.on.iter().map(|(_, h)| f64::from(h.strength)).sum::<f64>() / total);
            let q = full.sqrt();
            let (d1, d2) = (sum(&starts, 1) / total, sum(&starts, 2) / starts.total_of(2));
            let (h1, h2) = (sum(&highs, 1) / highs.total_of(1), sum(&highs, 2) / highs.total_of(2));
            let (f1, f2) = (sum(&fulls, 1) / fulls.total_of(1), sum(&fulls, 2) / fulls.total_of(2));
            let back = |s: &Starts| {
                let mut sides = [0.0_f64; 2];
                for (n, _) in &fit.on {
                    sides[n % 2] += f64::from(s.near(fit.line.at(*n), 6.0).map_or(0.0, |h| h.strength)).powi(2);
                }
                (sides[0] - sides[1]).abs() / s.total_of(2)
            };
            let (bh, bf, bd) = (back(&highs), back(&fulls), back(&starts));
            let v = vec![
                q * (d2 + h2),
                q * (d2 + h2 + bh),
                q * (d2 + h2 + 2.0 * bh),
                q * (d2 + h2 + 4.0 * bh),
                q * (d2 + 2.0 * bh),
                q * (d2 + bh),
                q * (d2 + h2 + bf),
                q * (d2 + h2 + bh + bd),
                q * (d1 + h1 + 2.0 * bh),
                full * (d2 + h2 + 2.0 * bh),
                d2 + h2 + 2.0 * bh,
                q * (f2 + h2 + 2.0 * bh),
                q * (f1 + f2 + bf),
            ];
            let found = Found { bpm: 60.0 / fit.line.gap * sound.rate, first: fit.line.first / sound.rate, sure: full };
            all.push((found, v));
        }
    }
    all
}
