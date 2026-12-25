//! The sound between two frames.
//!
//! A player whose clock is a little faster than the mixer's is read a little faster too, so most of the time the place to
//! read lies between two of its numbers. The number there is calculated from the 48 around it (a sine divided by its angle,
//! under a Kaiser window). Only plus, minus, times, divide and square root, so every processor gives the same bits.

use mixer_core::Frame;
use std::f64::consts::PI;

/// How many numbers around a place count.
pub(crate) const TAPS: usize = 2 * HALF;

/// Half of them come after the place. The mixer has to wait for those.
pub(crate) const HALF: usize = 24;

/// Places between two frames that are calculated in advance. The rest lies on a straight line between two of them.
const PLACES: usize = 512;

/// How the window falls. More makes the sound between the frames cleaner, and starts to take treble away earlier.
const WINDOW: f64 = 10.0;

#[derive(Debug)]
pub(crate) struct Between(Vec<[f64; TAPS]>);

/// The sine of half a turn times `x`, for `x` from 0 to 1.
fn sine(x: f64) -> f64 {
    let angle = x.min(1.0 - x) * PI;
    let mut sum = 1.0;
    let mut k = 25.0;
    while k > 1.0 {
        sum = 1.0 - sum * angle * angle / (k * (k - 1.0));
        k -= 2.0;
    }
    angle * sum
}

/// The Bessel function I0, for the window.
fn bessel(x: f64) -> f64 {
    let (mut sum, mut part, mut k) = (1.0, 1.0, 1.0);
    while k < 40.0 {
        part *= (x / 2.0 / k) * (x / 2.0 / k);
        sum += part;
        k += 1.0;
    }
    sum
}

fn row(place: f64) -> [f64; TAPS] {
    let mut row = [0.0; TAPS];
    let sine = sine(place);
    for (i, to) in row.iter_mut().enumerate() {
        let whole = i as f64 - (HALF as f64 - 1.0);
        let x = whole - place;
        let sinc = if x == 0.0 {
            1.0
        } else {
            // The sine of (whole - place) half turns.
            (if (i + HALF).is_multiple_of(2) { sine } else { -sine }) / (PI * x)
        };
        let side = x / HALF as f64;
        *to = sinc * bessel(WINDOW * (1.0 - side * side).max(0.0).sqrt()) / bessel(WINDOW);
    }
    let all: f64 = row.iter().sum();
    row.map(|x| x / all)
}

impl Between {
    pub(crate) fn new() -> Self {
        Self((0..=PLACES).map(|p| row(p as f64 / PLACES as f64)).collect())
    }

    /// The sound at `part` of the way, from 0 to 1, between the two middle ones of these frames.
    pub(crate) fn at(&self, around: &[Frame], part: f64) -> [f64; 2] {
        let place = part * PLACES as f64;
        let p = place as usize;
        let (Some(low), Some(high)) = (self.0.get(p), self.0.get(p + 1)) else { return [0.0; 2] };
        let on = place - p as f64;
        let mut sum = [0.0; 2];
        for ((low, high), x) in low.iter().zip(high).zip(around) {
            let weight = low + on * (high - low);
            sum = [sum[0] + weight * f64::from(x[0]), sum[1] + weight * f64::from(x[1])];
        }
        sum
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::disallowed_macros)]
    use super::*;

    #[test]
    fn on_a_frame_it_is_that_frame() {
        let it = Between::new();
        let around: Vec<Frame> = (0..TAPS).map(|i| [i as f32 * 0.01 - 0.3, 0.5 - i as f32 * 0.02]).collect();
        assert_eq!(it.at(&around, 0.0), around[HALF - 1].map(f64::from));
    }

    /// The largest mistake for a wave of this frequency, at places all over the way, as a part of the wave.
    fn mistake(hz: f64) -> f64 {
        let it = Between::new();
        let turn = 2.0 * PI * hz / 48_000.0;
        let mut worst: f64 = 0.0;
        for step in 0..97 {
            let part = (f64::from(step) + 0.37) / 97.0;
            for start in 0..16 {
                let angle = |x: f64| turn * (x - (HALF as f64 - 1.0)) + f64::from(start) * PI / 8.0;
                let around: Vec<Frame> = (0..TAPS).map(|i| [angle(i as f64).sin() as f32, 0.0]).collect();
                let right = angle(HALF as f64 - 1.0 + part).sin();
                worst = worst.max((it.at(&around, part)[0] - right).abs());
            }
        }
        20.0 * worst.log10()
    }

    #[test]
    fn between_two_frames_it_is_the_wave() {
        for (hz, most) in
            [(50.0, -95.0), (1_000.0, -95.0), (5_000.0, -95.0), (10_000.0, -95.0), (18_000.0, -90.0), (20_000.0, -90.0)]
        {
            let db = mistake(hz);
            println!("{hz} Hz: {db:.1} dB");
            assert!(db < most, "{hz} Hz: {db:.1} dB");
        }
    }
}
