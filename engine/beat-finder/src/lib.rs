//! Finds the tempo and the beats of a track, without AI.
//!
//! It works in five steps:
//!
//! 1. [`loudness`]: how loud the low sounds, the drums and everything together are, for each millisecond.
//! 2. [`tempo`]: the few tempos that fit the rises of the whole track best.
//! 3. [`grid`]: for each of them, a few grids with many drums exactly on them. The loudest drums show the tempo.
//! 4. [`rhythm`]: which of the grids with that tempo is on the beats. A bass between the beats can be the loudest.
//! 5. [`moved`]: whether every part of the track has its drums on that grid.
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
use grid::{Drums, Fit, Line};
use heard::Grid;
pub use heard::{Bar, Heard};
use loudness::Loudness;
use moved::Misses;
use rhythm::Rhythm;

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
/// When the best grid scores less than this, most drums are somewhere else, and that is a doubt. Of 4108 right answers
/// that were sure, one had less.
const FAINT: f64 = 0.03;
/// When more than this part of the track misses the grid, there is no steady tempo. A listener who agrees with the grid
/// can still save it.
const NOT_STEADY: f64 = 0.25;
/// A tempo can be the right one when its best grid scores at least this part of the best score of all.
const NEAR: f64 = 0.8;
/// When the witnesses prefer our grid this much to the next one, it is just sure.
const CLEAR: f64 = 2.25;

/// How much the listener counts against our own score for the tempo, as a power.
const TRUST: i32 = 3;
/// How much the listener counts against the witnesses.
const LISTENER: f64 = 3.7;
/// When the listener agrees less than this with the best grid, that is a doubt.
const AGREED: f64 = 0.85;
/// The listener can also be wrong. When the drums on the best grid with that tempo have less than this part of the best
/// score of all tempos, that is a doubt. Of 173 wrong grids from listeners who counted 3 beats for 4 kicks, or 3 for 2,
/// 169 had less. Of 1352 right grids with the AI model, none had less than 0.77.
const OWN: f64 = 0.65;
/// When the witnesses prefer another place for the beats this much to the one that the listener chose, that is a doubt
/// too. Of the same right grids, 9 had more. Of 81 wrong grids from listeners who were half a beat off, 63 had more.
const AGAINST: f64 = 1.8;
/// When the listener agrees with the grid, softer drums are enough. People who play without a click stay below 4.5 here,
/// but there the listener agrees 0.75 at most.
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
    search(Loudness::of(track), heard)
}

fn search(mut sound: Loudness, heard: Option<&Heard>) -> Option<Found> {
    let silence = sound.cut_silence() as f64;
    let rate = sound.rate;
    let tempos = tempo::likely(&sound, SLOWEST, 2.0 * SLOWEST, 8);
    let (drums, rhythm) = (Drums::of(&sound), Rhythm::of(sound));
    // The listener heard the silence too.
    let grid = |line: Line| Grid::of(Line { first: line.first + silence, ..line }, rate);
    let beats = heard.map(Heard::beats).unwrap_or_default();
    let agrees = |fit: &Fit| heard.map(|h| h.agrees(&beats, grid(fit.line)));
    let trust = |fit: &Fit| agrees(fit).unwrap_or(1.0).max(0.1);

    let fits: Vec<Fit> = tempos.iter().flat_map(|bpm| fits(&drums, 60.0 / bpm * rate)).collect();
    let Choice { fit, own, clear, against } = choose(&fits, &rhythm, trust)?;
    let (sharp, agreed) = (fit.sharp(), agrees(fit));
    let misses = Misses::of(&drums.main, fit.line);
    let steady =
        if agreed.is_some_and(|a| a >= AGREED) { sharp >= SOFT } else { sharp >= SHARP && misses.share <= NOT_STEADY };
    if fit.on.len() < FEWEST || !steady {
        return None;
    }
    let doubts = [
        sharp / VERY_SHARP,
        DOUBT * fit.score / FAINT,
        DOUBT * clear / CLEAR,
        DOUBT * own / OWN,
        1.0 - (1.0 - DOUBT) * misses.worst,
        1.0 - (1.0 - DOUBT) * against / AGAINST,
        agreed.map_or(1.0, |a| a / AGREED),
    ];
    let line = fit.rounded(fit.line.to_start(&drums, &fit.on), rate);
    let (bar, beat) = heard.map_or((Bar::Unknown, 0), |h| h.bar(grid(line)));
    // The first clear drum, or the first bar from there on.
    let start = fit.on[0].0;
    let start = if matches!(bar, Bar::Sure | Bar::Unsure) { start + (beat + 4 - start % 4) % 4 } else { start };
    Some(Found {
        bpm: 60.0 / line.gap * rate,
        first: (silence + line.at(start)) / rate,
        sure: doubts.into_iter().fold(1.0, f64::min).max(0.0),
        bar,
    })
}

/// A few grids with this gap between the beats.
fn fits(drums: &Drums, gap: f64) -> Vec<Fit> {
    drums.main.places(gap).into_iter().filter_map(|first| Fit::of(drums, gap, first)).collect()
}

/// The best grid.
struct Choice<'a> {
    fit: &'a Fit,
    /// How loud the drums on the best grid with this tempo are, compared with the best grid of all tempos. The listener
    /// has no say in it. This is the only number here that knows whether the tempo is right.
    own: f64,
    /// How much better the grid is than the next one with this tempo.
    clear: f64,
    /// How much better another one with this tempo is without the listener.
    against: f64,
}

/// `trust` says how much the listener agrees with a grid. It is 1 for all of them when nobody listened.
fn choose<'a>(fits: &'a [Fit], rhythm: &Rhythm, trust: impl Fn(&Fit) -> f64) -> Option<Choice<'a>> {
    // First the tempo: the loudest drums show it, also when they aren't on the beats.
    let score = |fit: &Fit| fit.score * trust(fit).powi(TRUST);
    let loudest = fits.iter().map(score).fold(0.0, f64::max);
    let loud: Vec<&Fit> = fits.iter().filter(|fit| score(fit) >= NEAR * loudest).collect();
    let best_of_all = best_score(fits.iter());
    // Then the place of the beats. A tempo that scores nearly as well can still win here.
    let fits: Vec<&Fit> = fits.iter().filter(|fit| loud.iter().any(|other| fit.same_tempo(other))).collect();
    let alone: Vec<f64> = fits.iter().map(|fit| rhythm.ask(fit).together()).collect();
    let both: Vec<f64> = fits.iter().zip(&alone).map(|(fit, alone)| alone + LISTENER * trust(fit).ln()).collect();
    let best = (0..fits.len()).max_by(|a, b| both[*a].total_cmp(&both[*b]))?;
    let others = (0..fits.len()).filter(|i| fits[*i].differs(fits[best]));
    Some(Choice {
        fit: fits[best],
        own: best_score(fits.iter().copied().filter(|fit| fit.same_tempo(fits[best]))) / best_of_all,
        clear: others.map(|i| both[best] - both[i]).fold(f64::INFINITY, f64::min),
        against: alone.iter().map(|x| x - alone[best]).fold(0.0, f64::max),
    })
}

fn best_score<'a>(fits: impl Iterator<Item = &'a Fit>) -> f64 {
    fits.map(|fit| fit.score).fold(1e-20, f64::max)
}
