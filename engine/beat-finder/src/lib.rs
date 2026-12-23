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
use grid::{Drums, Fit};
use loudness::Loudness;

/// The answer is always from here up to twice as fast. Dance music lies there. The same beats also fit half and twice
/// the tempo, so a track of 70 is reported as 140, and one of 190 as 95.
pub const SLOWEST: f64 = 90.0;

/// What a listener that knows music hears at each moment of a track. It knows which beat is the first one of a bar, but
/// its times are only good to about 20 ms.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    /// Numbers per second in the lists.
    pub rate: f64,
    /// How sure it is that a beat is here. Above 0 is more likely than not.
    pub beat: Vec<f32>,
    /// The same for the first beat of a bar.
    pub first: Vec<f32>,
}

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

/// With fewer drums than this on the grid, the tempo isn't known well enough.
const FEWEST: usize = 16;
/// A grid needs this much more drums exactly on it than chance puts there, see [`Fit::sharp`]. People who play without
/// a click stay below 5. Real steady tracks start at about 6, and most of them are far above 12.
const SHARP: f64 = 6.0;
/// From here on, there is no doubt.
const VERY_SHARP: f64 = 12.0;
/// The track is looked at in 8 parts. When the drums of more parts than this miss the grid, the tempo changes on
/// the way.
const WEAK_PARTS: usize = 3;
/// When the second-best grid scores this much less than the best one, there is no doubt. Between a kick and a bass
/// that plays between the kicks, it can be closer than that.
const CLEAR: f64 = 0.5;

/// Finds the steady tempo of a whole track, and where its beats are. `None` when there is none: a wrong grid is worse
/// than no grid. A track that is still being decoded counts as far as it is ready.
pub fn find(track: &Track) -> Option<Found> {
    let sound = Loudness::of(track);
    let drums = Drums::of(&sound);
    let mut fits: Vec<Fit> = Vec::new();
    for bpm in tempo::likely(&sound, SLOWEST, 2.0 * SLOWEST, 8) {
        let gap = 60.0 / bpm * sound.rate;
        fits.extend(drums.places(gap).into_iter().filter_map(|first| Fit::of(&drums, gap, first)));
    }
    fits.sort_by(|a, b| b.score.total_cmp(&a.score));
    let best = fits.first()?;
    let (sharp, weak) = (best.sharp(), best.weak_parts(&drums));
    if best.on.len() < FEWEST || sharp < SHARP || weak > WEAK_PARTS {
        return None;
    }
    let other = fits.iter().find(|f| f.differs(best)).map_or(0.0, |f| f.score);
    let doubts = [sharp / VERY_SHARP, (1.0 - other / best.score) / CLEAR, 1.0 - weak as f64 / (WEAK_PARTS + 1) as f64];
    let line = best.rounded(best.line.to_start(&drums, &best.on), sound.rate);
    Some(Found {
        bpm: 60.0 / line.gap * sound.rate,
        first: line.at(best.on[0].0) / sound.rate,
        sure: doubts.into_iter().fold(1.0, f64::min).max(0.0),
    })
}
