//! Finds the tempo and the beats of a track, without AI.
//!
//! It works in five steps:
//!
//! 1. [`loudness`]: how loud the low sounds, the drums and everything together are, for each millisecond.
//! 2. [`tempo`]: the few tempos that fit the rises of the whole track best.
//! 3. [`grid`]: for each of them, a few grids with many drums exactly on them. The loudest drums show the tempo.
//! 4. [`rhythm`]: which of the grids with that tempo is on the beats. A bass between the beats can be the loudest.
//! 5. [`moved`]: whether the whole track stays on that grid.
//!
//! An AI model can help, if there is one ([`Heard`]). It chooses between the grids too, and knows the first beat of the
//! bar.
#![forbid(unsafe_code)]

mod grid;
mod heard;
mod loudness;
mod moved;
mod rhythm;
mod tempo;

use deck_core::Track;
use grid::{Drums, Fit};
use heard::Grid;
pub use heard::{Bar, Heard};
use loudness::Loudness;
use rhythm::Rhythm;
use tempo::Rises;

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
/// With this many doubts that the tempo is steady, there is no answer. One is a doubt.
const NOT_STEADY: f64 = 3.0;
/// A tempo can be the right one when its best grid scores at least this part of the best score of all.
const NEAR: f64 = 0.8;
/// When the witnesses prefer our grid this much to the next one, it is just sure.
const CLEAR: f64 = 2.25;
/// When a part of the track fits another tempo this much better, see [`tempo::another`], that alone is a doubt. The worst of
/// 664 right grids had 1.31, and 36 medleys had 2.4 or more.
const ANOTHER: f64 = 1.4;

/// How much the listener counts against our own score for the tempo, as a power.
const TRUST: i32 = 3;
/// How much the listener counts against the witnesses.
const LISTENER: f64 = 3.0;
/// When the witnesses prefer another grid this much to the one that the listener chose, that is a doubt too. Of 525 right
/// grids, two had more than 2, and the worst had 3.1. A wrong one had 6.
const AGAINST: f64 = 3.0;
/// When the listener agrees less than this with the best grid, that is a doubt too.
const AGREED: f64 = 0.85;
/// When the listener agrees that much, softer drums are enough, also when some parts miss the grid. People who play
/// without a click stay below 4.5 here, but there the listener agrees 0.75 at most.
const SOFT: f64 = 3.0;

/// Below this number, an answer is a doubt.
const DOUBT: f64 = 0.8;

/// Finds the steady tempo of a whole track, and where its beats are. `None` when there is none: a wrong grid is worse
/// than no grid. A track that is still being decoded counts as far as it is ready.
pub fn find(track: &Track) -> Option<Found> {
    find_with(track, None)
}

/// The same, with the help of someone who listened to this track.
pub fn find_with(track: &Track, heard: Option<&Heard>) -> Option<Found> {
    let sound = Loudness::of(track);
    let (drums, rhythm, rises) = (Drums::of(&sound), Rhythm::of(&sound), Rises::of(&sound));
    let beats = heard.map(Heard::beats).unwrap_or_default();
    let agrees = |fit: &Fit| heard.map(|h| h.agrees(&beats, Grid::of(fit.line, sound.rate)));
    let trust = |fit: &Fit| agrees(fit).unwrap_or(1.0).max(0.1);

    let fits = fits(&drums, &rises, sound.rate);
    let Choice { fit, clear, against } = choose(&fits, &rhythm, trust)?;
    let (sharp, agreed) = (fit.sharp(), agrees(fit));
    // Each of the two sees some changes of the tempo that the other one hardly sees.
    let moves = moved::doubt(&rhythm.starts, fit.line)
        + tempo::another(&rises, 60.0 / fit.line.gap * sound.rate, SLOWEST) / ANOTHER;
    let enough = if agreed.is_some_and(|a| a >= AGREED) { sharp >= SOFT } else { sharp >= SHARP && moves < NOT_STEADY };
    if fit.on.len() < FEWEST || !enough {
        return None;
    }
    let doubts = [
        sharp / VERY_SHARP,
        1.0 - (1.0 - DOUBT) * moves,
        DOUBT * clear / CLEAR,
        agreed.map_or(1.0, |a| a / AGREED),
        1.0 - (1.0 - DOUBT) * against / AGAINST,
    ];
    let line = fit.rounded(fit.line.to_start(&drums, &fit.on), sound.rate);
    let (bar, beat) = heard.map_or((Bar::Unknown, 0), |h| h.bar(Grid::of(line, sound.rate)));
    // The first clear drum, or the first bar from there on.
    let start = fit.on[0].0;
    let start = if matches!(bar, Bar::Sure | Bar::Unsure) { start + (beat + 4 - start % 4) % 4 } else { start };
    Some(Found {
        bpm: 60.0 / line.gap * sound.rate,
        first: line.at(start) / sound.rate,
        sure: doubts.into_iter().fold(1.0, f64::min).max(0.0),
        bar,
    })
}

/// A few grids for each tempo that could fit.
fn fits(drums: &Drums, rises: &Rises, rate: f64) -> Vec<Fit> {
    let mut fits = Vec::new();
    for bpm in tempo::likely(rises, SLOWEST, 2.0 * SLOWEST, 8) {
        let gap = 60.0 / bpm * rate;
        fits.extend(drums.places(gap).into_iter().filter_map(|first| Fit::of(drums, gap, first)));
    }
    fits
}

/// The best grid.
struct Choice<'a> {
    fit: &'a Fit,
    /// How much better it is than the next one.
    clear: f64,
    /// How much better another one is without the listener.
    against: f64,
}

/// `trust` says how much the listener agrees with a grid. It is 1 for all of them when nobody listened.
fn choose<'a>(fits: &'a [Fit], rhythm: &Rhythm, trust: impl Fn(&Fit) -> f64) -> Option<Choice<'a>> {
    // First the tempo: the loudest drums show it, also when they aren't on the beats.
    let score = |fit: &Fit| fit.score * trust(fit).powi(TRUST);
    let loudest = fits.iter().map(score).fold(0.0, f64::max);
    let loud: Vec<&Fit> = fits.iter().filter(|fit| score(fit) >= NEAR * loudest).collect();
    // Then the place of the beats. A tempo that scores nearly as well can still win here.
    let fits: Vec<&Fit> = fits.iter().filter(|fit| loud.iter().any(|other| fit.same_tempo(other))).collect();
    let own: Vec<f64> = fits.iter().map(|fit| rhythm.ask(fit).together()).collect();
    let both: Vec<f64> = fits.iter().zip(&own).map(|(fit, own)| own + LISTENER * trust(fit).ln()).collect();
    let best = (0..fits.len()).max_by(|a, b| both[*a].total_cmp(&both[*b]))?;
    let others = (0..fits.len()).filter(|i| fits[*i].differs(fits[best]));
    Some(Choice {
        fit: fits[best],
        clear: others.map(|i| both[best] - both[i]).fold(f64::INFINITY, f64::min),
        against: own.iter().map(|x| x - own[best]).fold(0.0, f64::max),
    })
}
