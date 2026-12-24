//! What `mixer/SPEC.md` asks for, as formulas. They come from its words, and nothing here was taken from the mixer.
//!
//! "24 dB per octave, and -3 dB at the edge" is a Butterworth filter of order 4. "12 dB per octave" with a lift at the edge is
//! a filter of order 2 with a resonance. Rule 20 to 27 say that the memory of the EQ doesn't depend on the knobs. So the
//! curve of a part that is not fully off has the same lower half as the one that is off.

use super::from_db;
use std::f64::consts::PI;

/// A digital filter has less room near half the rate, so the usual way to build one (the bilinear transform) bends its
/// frequencies. At the edge both are the same.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Scale {
    /// The words of the spec, for a filter without a rate.
    Plain,
    /// The same filter, built the usual way at this rate.
    Bent(u32),
}

impl Scale {
    fn of(self, hz: f64) -> f64 {
        match self {
            Scale::Plain => hz,
            Scale::Bent(rate) => (PI * hz / f64::from(rate)).tan(),
        }
    }
}

pub const BASS: f64 = 200.0;
pub const TREBLE: f64 = 2_500.0;

/// The volume at `hz` when the bass has the volume `g` and the rest is in the middle.
pub fn bass(g: f64, hz: f64, scale: Scale) -> f64 {
    let w = (scale.of(hz) / scale.of(BASS)).powi(8);
    ((g * g + w) / (1.0 + w)).sqrt()
}

/// The same for the treble.
pub fn treble(g: f64, hz: f64, scale: Scale) -> f64 {
    let w = (scale.of(TREBLE) / scale.of(hz)).powi(8);
    ((g * g + w) / (1.0 + w)).sqrt()
}

/// The same for the middle: a band stop of order 8, with 24 dB per octave on each side and -3 dB at both edges.
pub fn middle(g: f64, hz: f64, scale: Scale) -> f64 {
    let (w, low, high) = (scale.of(hz), scale.of(BASS), scale.of(TREBLE));
    // The two slopes, seen from the middle of the band.
    let v = ((w * w - low * high) / (w * (high - low))).powi(8);
    ((g * g + v) / (1.0 + v)).sqrt()
}

/// Two knobs at the left end, the third in the middle: only the bass, only the middle or only the treble is left. "The same
/// slopes" as with one knob (rule 24), so the middle alone is what is left without the bass and without the treble.
pub fn only(part: usize, hz: f64, scale: Scale) -> f64 {
    let (low, high) = (scale.of(hz) / scale.of(BASS), scale.of(TREBLE) / scale.of(hz));
    match part {
        0 => 1.0 / (1.0 + low.powi(8)).sqrt(),
        1 => bass(0.0, hz, scale) * treble(0.0, hz, scale),
        _ => 1.0 / (1.0 + high.powi(8)).sqrt(),
    }
}

/// The edge of the filter for a place of its knob from -1 to 1, in Hz (rules 31 and 33).
pub fn edge(place: f64) -> f64 {
    let way = ((place.abs() - 0.08) / 0.92).clamp(0.0, 1.0);
    if place < 0.0 { 20_000.0 * (80.0_f64 / 20_000.0).powf(way) } else { 20.0 * (10_000.0_f64 / 20.0).powf(way) }
}

/// The lift of the sounds at the edge, in dB, from 30% of the way on (rule 34). The normal setting is 0.4.
pub fn lift_db(setting: f64) -> f64 {
    -3.0 + 15.0 * setting
}

/// The volume at `hz` of a filter with this edge and lift. `keeps_bass` is the left side of the knob.
pub fn filter(edge: f64, lift_db: f64, keeps_bass: bool, hz: f64, scale: Scale) -> f64 {
    let ratio = scale.of(hz) / scale.of(edge);
    let w = if keeps_bass { ratio } else { 1.0 / ratio };
    let q = from_db(lift_db);
    1.0 / ((1.0 - w * w).powi(2) + (w / q).powi(2)).sqrt()
}

/// A perfect filter whose knob moves: its edge and its lift are new in every frame, and each side of the knob has a memory of
/// its own. The spec says that the filter fades in over the first 8% of the way and that the lift grows until 30%, and leaves
/// open how. Here both have a soft start and a soft end, because a corner would be heard.
pub fn moving_filter(
    sound: impl Iterator<Item = f64>,
    places: impl Iterator<Item = f64>,
    lift: f64,
    rate: u32,
) -> Vec<f64> {
    let mut memory = [[0.0_f64; 2]; 2];
    sound
        .zip(places)
        .map(|(x, place)| {
            let soft = |way: f64| way.clamp(0.0, 1.0).powi(2) * (3.0 - 2.0 * way.clamp(0.0, 1.0));
            let resting = 1.0 / from_db(-3.0103);
            let damp = 1.0 / from_db(-3.0103 + (lift + 3.0103) * soft((place.abs() - 0.08) / 0.22));
            let mut out = x;
            for (left, m) in [true, false].into_iter().zip(&mut memory) {
                let here = left == (place < 0.0);
                // The side that isn't used waits at the start of its way.
                let hz = edge(if here {
                    place
                } else if left {
                    -0.01
                } else {
                    0.01
                });
                let k = if here { damp } else { resting };
                // The usual state variable filter, with the bilinear transform.
                let g = (PI * hz.min(0.49 * f64::from(rate)) / f64::from(rate)).tan();
                let band = (m[0] + g * (x - m[1])) / (1.0 + g * (g + k));
                let low = m[1] + g * band;
                *m = [2.0 * band - m[0], 2.0 * low - m[1]];
                if here {
                    let filtered = if left { low } else { x - k * band - low };
                    out = x + soft(place.abs() / 0.08) * (filtered - x);
                }
            }
            out
        })
        .collect()
}

/// The three followers of rule 5, after a sudden move `seconds` ago: the part of the way that is done.
pub fn followed(seconds: f64) -> f64 {
    let t = (seconds / 0.0015).max(0.0);
    1.0 - (-t).exp() * (1.0 + t + 0.5 * t * t)
}

/// How many frames one step has (rule 3).
pub fn step_frames(rate: u32) -> usize {
    match rate {
        0..=48_000 => 16,
        48_001..=96_000 => 32,
        _ => 64,
    }
}

/// The place of a control that runs after `hand`, for each number of `hand`. There are `rate` of them in a second.
pub fn follow(hand: impl Iterator<Item = f64>, start: f64, rate: f64) -> Vec<f64> {
    let part = 1.0 - (-1.0 / (0.0015 * rate)).exp();
    let mut memory = [start; 3];
    hand.map(|mut x| {
        for m in &mut memory {
            *m += part * (x - *m);
            x = *m;
        }
        x
    })
    .collect()
}
