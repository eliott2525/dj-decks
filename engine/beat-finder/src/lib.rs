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

/// Below this part of all clear drums on the grid, a tempo isn't steady. By chance, about a quarter of them is on it.
const STEADY: f64 = 0.5;

/// With fewer drums than this, the tempo isn't known well enough.
const FEWEST: usize = 16;

/// When the second-best grid scores this much less than the best one, there is no doubt. Between a kick and a bass
/// that plays between the kicks, it can be closer than that.
const CLEAR: f64 = 0.4;

/// Finds the steady tempo of a whole track, and where its beats are. `None` when there is none: a wrong grid is worse
/// than no grid. A track that is still being decoded counts as far as it is ready.
pub fn find(track: &Track) -> Option<Found> {
    look(track).0
}

#[doc(hidden)]
pub fn look(track: &Track) -> (Option<Found>, String) {
    let sound = Loudness::of(track);
    let drums = Drums::of(&sound);
    let mut fits: Vec<Fit> = Vec::new();
    for bpm in tempo::likely(&sound, SLOWEST, 2.0 * SLOWEST, 8) {
        let gap = 60.0 / bpm * sound.rate;
        fits.extend(drums.places(gap).into_iter().filter_map(|first| Fit::of(&drums, gap, first)));
    }
    fits.sort_by(|a, b| b.score.total_cmp(&a.score));
    let Some(best) = fits.first() else { return (None, "nothing".into()) };
    let other = fits.iter().find(|f| f.differs(best)).map_or(0.0, |f| f.score);
    let share = best.on.len() as f64 / best.near.len().max(1) as f64;
    let raw = 60.0 / best.line.gap * sound.rate;
    let list = |v: Vec<f64>| v.iter().map(|x| format!("{:.0}", 100.0 * x)).collect::<Vec<_>>().join(",");
    let mut text = format!(
        " | raw {raw:.4} share {share:.2} n{} next {:.2} full {:.2} score {:.2} s1 {} s2 {} s4 {}",
        best.near.len(),
        other / best.score,
        best.full,
        best.score,
        list(best.shares(8, 1.0)),
        list(best.shares(8, 2.0)),
        list(best.shares(8, 4.0))
    );
    let others: Vec<String> = fits
        .iter()
        .take(12)
        .map(|f| {
            let s = |on| 100.0 * f.shares(1, on)[0];
            format!(
                "{:.3}:{:.0}:{:.2}:{:.0}/{:.0}/{:.0}",
                60.0 / f.line.gap * sound.rate,
                f.line.first,
                f.score,
                s(1.0),
                s(2.0),
                s(4.0)
            )
        })
        .collect();
    text += &format!(" fits {}", others.join(" "));
    if share < STEADY || best.on.len() < FEWEST {
        return (None, text);
    }
    let line = best.line.to_start(&drums, &best.on);
    text += &format!(" moved {:+.1}", line.first - best.line.first);
    let round = best.rounded(line, sound.rate);
    let found = Found {
        bpm: 60.0 / round.gap * sound.rate,
        first: round.at(best.on[0].0) / sound.rate,
        sure: share * ((1.0 - other / best.score) / CLEAR).clamp(0.0, 1.0),
    };
    (Some(found), text)
}

#[doc(hidden)]
pub fn profile(track: &Track, found: Found) -> String {
    let sound = Loudness::of(track);
    let drums = Drums::of(&sound);
    let line = grid::Line { first: found.first * sound.rate, gap: 60.0 / found.bpm * sound.rate };
    drums.profile_text(line, sound.full.len())
}
