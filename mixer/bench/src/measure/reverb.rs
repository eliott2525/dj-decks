//! How a room dies away, how dense it is, and whether single notes stick out of it.

use super::fourier::{energy, octave};
use super::{SETTLED, frames, open_with, through};
use crate::{Mix, signals};
use mixer_core::{Channel, Control, Frame};

/// What comes out of the reverb alone after one impulse, as a factor of it.
pub fn answer(mix: &mut impl Mix, length: f64, seconds: f64) -> Vec<Frame> {
    use Control::*;
    let rate = mix.rate();
    let start = frames(SETTLED, rate);
    let moves = open_with(&[(Reverb(Channel::A), 1.0), (ReverbAmount, 1.0), (ReverbLength, length)]);
    let sound = signals::impulse(1.0, start, start + frames(seconds, rate));
    through(mix, &moves, &sound).room.split_off(start)
}

pub fn side(sound: &[Frame], side: usize) -> Vec<f64> {
    sound.iter().map(|x| f64::from(x[side])).collect()
}

/// The first frame that isn't 0 on this side, in milliseconds.
pub fn starts_ms(sound: &[f64], rate: u32) -> f64 {
    sound.iter().position(|x| *x != 0.0).map_or(f64::NAN, |i| i as f64 * 1000.0 / f64::from(rate))
}

/// How much sound is still to come at each frame, in dB of all of it (Schroeder).
pub fn still_to_come(sound: &[f64]) -> Vec<f64> {
    let mut sum = 0.0;
    let mut out: Vec<f64> = sound
        .iter()
        .rev()
        .map(|x| {
            sum += x * x;
            sum
        })
        .collect();
    out.reverse();
    let whole = out.first().copied().unwrap_or(0.0);
    out.iter().map(|e| 10.0 * (e / whole).log10()).collect()
}

/// The seconds that the sound needs to lose 60 dB in the octave around `hz`, from the time between two volumes on the way.
/// The recording must go on until it is far below `to`.
pub fn time_to_60(sound: &[f64], hz: f64, rate: u32, from: f64, to: f64) -> f64 {
    let way = still_to_come(&octave(sound, hz, rate));
    let when = |db: f64| way.iter().position(|v| *v <= db).map_or(f64::NAN, |i| i as f64);
    (when(to) - when(from)) / f64::from(rate) * 60.0 / (from - to)
}

/// How dense the echoes are at `at` seconds: 1.0 is as dense as noise, 0 is single echoes (Abel and Huang). It counts how
/// many numbers in 20 ms are further out than the usual one, against noise.
pub fn density(sound: &[f64], at: f64, rate: u32) -> f64 {
    // The part of noise that is further out than its usual number: erfc(1 / sqrt 2).
    const NOISE: f64 = 0.317_310_507_862_914;
    let half = frames(0.01, rate);
    let mid = frames(at, rate);
    let Some(piece) = mid.checked_sub(half).and_then(|a| sound.get(a..mid + half)) else {
        return f64::NAN;
    };
    let weight = |i: usize| (std::f64::consts::PI * (i as f64 + 0.5) / piece.len() as f64).sin().powi(2);
    let whole: f64 = (0..piece.len()).map(weight).sum();
    let usual = (piece.iter().enumerate().map(|(i, x)| weight(i) * x * x).sum::<f64>() / whole).sqrt();
    let far: f64 = piece.iter().enumerate().filter(|(_, x)| x.abs() > usual).map(|(i, _)| weight(i)).sum();
    far / whole / NOISE
}

/// The mean density from `from` to `to` seconds, and the lowest one.
pub fn density_between(sound: &[f64], from: f64, to: f64, rate: u32) -> (f64, f64) {
    let steps = ((to - from) / 0.005).ceil().max(1.0) as usize;
    let all: Vec<f64> =
        (0..=steps).map(|i| density(sound, from + i as f64 * (to - from) / steps as f64, rate)).collect();
    (all.iter().sum::<f64>() / all.len() as f64, all.iter().copied().fold(f64::INFINITY, f64::min))
}

/// The part from `from` to `to` seconds, with the dying away taken out: every moment is as loud as the first one.
pub fn evened(sound: &[f64], from: f64, to: f64, time_to_60: f64, rate: u32) -> Vec<f64> {
    let (a, b) = (frames(from, rate), frames(to, rate).min(sound.len()));
    let grow = |i: usize| super::from_db(60.0 * i as f64 / f64::from(rate) / time_to_60);
    sound[a..b].iter().enumerate().map(|(i, x)| x * grow(i)).collect()
}

/// The loudest single note of a piece against everything else within half an octave on each side of it, in dB, and
/// where it is. Below 0 the note is quieter than the rest of the notes around it. Looks from `low` to `high` Hz.
pub fn loudest_note(piece: &[f64], low: f64, high: f64, rate: u32) -> (f64, f64) {
    let energy = energy(piece);
    let length = (energy.len() - 1) * 2;
    let place = |hz: f64| (hz * length as f64 / f64::from(rate)) as usize;
    // The soft start and end of the piece make a single note this wide on each side.
    let width = 2 * length.div_ceil(piece.len());
    let mut sums = vec![0.0; energy.len() + 1];
    for (i, e) in energy.iter().enumerate() {
        sums[i + 1] = sums[i] + e;
    }
    let sum = |a: usize, b: usize| sums[b.min(energy.len())] - sums[a];
    let half = 2.0_f64.powf(0.5);
    let mut worst = (f64::NEG_INFINITY, 0.0);
    for i in place(low)..place(high) {
        if energy[i] < energy[i - 1] || energy[i] < energy[i + 1] {
            continue;
        }
        let note = sum(i - width, i + width + 1);
        let rest = sum((i as f64 / half) as usize, (i as f64 * half) as usize + 1) - note;
        let ratio = 10.0 * (note / rest).log10();
        if ratio > worst.0 {
            worst = (ratio, i as f64 * f64::from(rate) / length as f64);
        }
    }
    worst
}

/// How loud a steady noise from `low` to `high` Hz comes back, in dB of what went in. It is the mean energy of the answer over
/// these frequencies, so no noise has to be played and nothing depends on luck.
pub fn returns_db(sound: &[f64], low: f64, high: f64, rate: u32) -> f64 {
    let n = sound.len().next_power_of_two();
    let mut x: Vec<_> = sound.iter().map(|&re| super::fourier::Complex { re, im: 0.0 }).collect();
    x.resize(n, Default::default());
    super::fourier::all(&mut x);
    let place = |hz: f64| (hz * n as f64 / f64::from(rate)) as usize;
    let part = &x[place(low)..place(high)];
    10.0 * (part.iter().map(|c| c.volume().powi(2)).sum::<f64>() / part.len() as f64).log10()
}
