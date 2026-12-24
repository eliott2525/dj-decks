//! How loud and how late each frequency comes out, from the answer to one single impulse.

use super::fourier::{Complex, one};
use super::{SETTLED, db, frames, open_with, through};
use crate::{Mix, signals};
use mixer_core::Control;

/// One frequency of a curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub hz: f64,
    /// 1.0 is unchanged.
    pub volume: f64,
    /// In radians, from minus half a turn to half a turn. The delay of the mixer is taken away.
    pub angle: f64,
}

impl Point {
    pub fn db(self) -> f64 {
        db(self.volume)
    }
}

/// `count` frequencies from `low` to `high`, with the same musical distance.
pub fn spread(low: f64, high: f64, count: usize) -> Vec<f64> {
    (0..count).map(|i| low * (high / low).powf(i as f64 / (count - 1) as f64)).collect()
}

/// What comes out after one impulse, as a factor of it, when every control stands still. `seconds` is how long it listens.
pub fn answer(mix: &mut impl Mix, places: &[(Control, f64)], seconds: f64) -> Vec<f64> {
    // Quiet enough that 9 dB of gain, 6 dB of EQ and 12 dB of lift stay under the limiter. A power of two changes no digit.
    const LEVEL: f32 = 0.0625;
    let rate = mix.rate();
    let start = frames(SETTLED, rate);
    let sound = signals::impulse(LEVEL, start, start + frames(seconds, rate));
    let room = through(mix, &open_with(places), &sound).room;
    room[start..].iter().map(|x| f64::from(x[0]) / f64::from(LEVEL)).collect()
}

/// The curve at chosen frequencies.
pub fn curve(mix: &mut impl Mix, places: &[(Control, f64)], hz: &[f64], seconds: f64) -> Vec<Point> {
    let rate = mix.rate();
    let answer = answer(mix, places, seconds);
    let end = answer.iter().rposition(|x| x.abs() > 1e-13).map_or(0, |i| i + 1);
    hz.iter().map(|&hz| point(&answer[..end], hz, rate)).collect()
}

/// One frequency of an answer that is already there.
pub fn point(answer: &[f64], hz: f64, rate: u32) -> Point {
    let c: Complex = one(answer.iter().copied(), hz, rate);
    Point { hz, volume: c.volume(), angle: c.angle() }
}

/// Where a filter of order 2 has turned the phase by a quarter, in Hz, and how loud it is there, in dB. That place is its
/// edge, whatever its lift is. `None` when there is no such place between `low` and `high`.
pub fn quarter_turn(answer: &[f64], low: f64, high: f64, rate: u32) -> Option<(f64, f64)> {
    let part = |hz: f64| one(answer.iter().copied(), hz, rate).re;
    let (mut a, mut b) = (low, high);
    let left = part(a).signum();
    if part(b).signum() == left {
        return None;
    }
    for _ in 0..30 {
        let m = (a * b).sqrt();
        if part(m).signum() == left {
            a = m;
        } else {
            b = m;
        }
    }
    let hz = (a * b).sqrt();
    Some((hz, point(answer, hz, rate).db()))
}
