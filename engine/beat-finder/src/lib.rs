//! Finds the tempo and the beats of a track, without AI.
//!
//! It works in three steps:
//!
//! 1. [`loudness`]: how loud the low sounds, the drums and everything together are, for each millisecond.
//! 2. [`tempo`]: the few tempos that fit the rises of the whole track best.
//! 3. [`grid`]: for each of them, the grid with the most drums exactly on it. The best grid wins, if it is good enough.
//!
//! An AI model can help, if there is one ([`Heard`]). It chooses between the grids, and knows the first beat of the
//! bar.
#![forbid(unsafe_code)]

mod grid;
mod heard;
mod loudness;
mod tempo;

use deck_core::Track;
use grid::{Drums, Fit};
use heard::Grid;
pub use heard::{Bar, Heard};
use loudness::Loudness;

/// The answer is always from here up to twice as fast. Dance music lies there. The same beats also fit half and twice
/// the tempo, so a track of 70 is reported as 140, and one of 190 as 95.
pub const SLOWEST: f64 = 90.0;

/// A steady tempo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    /// Beats per minute.
    pub bpm: f64,
    /// The time of a beat, in seconds. The first beat of a bar, if `bar` says so.
    pub first: f64,
    /// How sure it is, from 0 to 1.
    pub sure: f64,
    pub bar: Bar,
}

/// With fewer drums than this on the grid, the tempo isn't known well enough.
const FEWEST: usize = 16;
/// A grid needs this much more drums exactly on it than chance puts there, see [`Fit::sharp`]. People who play without
/// a click stay below 5. Real steady tracks start at about 6, and most of them are far above 12.
const SHARP: f64 = 6.0;
/// From here on, there is no doubt.
const VERY_SHARP: f64 = 12.0;
/// When the drums miss the grid in more than 3 of 8 parts of the track, the tempo changes on the way.
const WEAK_PARTS: f64 = 3.0 / 8.0;
/// One part that misses the grid is already a doubt. With this many, nothing is sure any more.
const DOUBTFUL_PARTS: f64 = 4.0;
/// When the second-best grid scores this much less than the best one, there is no doubt. Between a kick and a bass
/// that plays between the kicks, it can be closer than that.
const CLEAR: f64 = 0.5;

/// How much the listener counts against our own score, as a power.
const TRUST: i32 = 3;
/// When the listener agrees less than this with the best grid, that is a doubt too.
const AGREED: f64 = 0.85;
/// When the listener agrees that much, softer drums are enough, also when some parts miss the grid. People who play
/// without a click stay below 4.5 here, but there the listener agrees 0.75 at most.
const SOFT: f64 = 3.0;
/// The listener can prefer a grid with far fewer or softer drums than the one we would take alone. When its score is
/// less than this part of ours, that is a doubt too. The wrong ones had 0.05 to 0.26, nearly all right ones over 0.4.
const LISTENER_ONLY: f64 = 0.375;

/// Finds the steady tempo of a whole track, and where its beats are. `None` when there is none: a wrong grid is worse
/// than no grid. A track that is still being decoded counts as far as it is ready.
pub fn find(track: &Track) -> Option<Found> {
    find_with(track, None)
}

/// The same, with the help of someone who listened to this track.
pub fn find_with(track: &Track, heard: Option<&Heard>) -> Option<Found> {
    let sound = Loudness::of(track);
    let drums = Drums::of(&sound);
    let beats = heard.map(Heard::beats).unwrap_or_default();
    let agrees = |fit: &Fit| heard.map(|h| h.agrees(&beats, Grid::of(fit.line, sound.rate)));
    let mut fits: Vec<Fit> = Vec::new();
    for bpm in tempo::likely(&sound, SLOWEST, 2.0 * SLOWEST, 8) {
        let gap = 60.0 / bpm * sound.rate;
        fits.extend(drums.places(gap).into_iter().filter_map(|first| Fit::of(&drums, gap, first)));
    }
    let loudest = fits.iter().map(|f| f.score).fold(0.0, f64::max);
    let trust = |fit: &Fit| agrees(fit).unwrap_or(1.0).max(0.1).powi(TRUST);
    for fit in &mut fits {
        fit.score *= trust(fit);
    }
    fits.sort_by(|a, b| b.score.total_cmp(&a.score));
    let best = fits.first()?;
    let (sharp, (weak, parts)) = (best.sharp(), best.weak_parts(&drums));
    let agreed = agrees(best);
    let steady = if agreed.is_some_and(|a| a >= AGREED) {
        sharp >= SOFT
    } else {
        sharp >= SHARP && weak as f64 <= WEAK_PARTS * parts as f64
    };
    if best.on.len() < FEWEST || !steady {
        return None;
    }
    let other = fits.iter().find(|f| f.differs(best)).map_or(0.0, |f| f.score);
    let clear = (1.0 - other / best.score) / CLEAR;
    let doubts = [
        sharp / VERY_SHARP,
        clear,
        agreed.map_or(1.0, |a| a / AGREED),
        best.score / trust(best) / loudest / LISTENER_ONLY,
        1.0 - weak as f64 / DOUBTFUL_PARTS,
    ];
    let line = best.rounded(best.line.to_start(&drums, &best.on), sound.rate);
    let (bar, beat) = heard.map_or((Bar::Unknown, 0), |h| h.bar(Grid::of(line, sound.rate)));
    // The first clear drum, or the first bar from there on.
    let start = best.on[0].0;
    let start = if matches!(bar, Bar::Sure | Bar::Unsure) { start + (beat + 4 - start % 4) % 4 } else { start };
    Some(Found {
        bpm: 60.0 / line.gap * sound.rate,
        first: line.at(start) / sound.rate,
        sure: doubts.into_iter().fold(1.0, f64::min).max(0.0),
        bar,
    })
}
