//! Test sounds made from formulas whose answer we know. Nothing here uses the bench, so a mistake in the bench can't
//! hide itself.

// Each test file uses only some of these.
#![allow(dead_code)]

use deck_core::{Frame, SILENCE};
use std::any::Any;
use std::f64::consts::TAU;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// The output rates we care about.
pub const RATES: [u32; 3] = [44_100, 48_000, 96_000];

/// The target for clicks in `engine/SPEC.md`, in dB.
pub const CLICK: f64 = -80.0;
/// The target for a kick without key lock, in milliseconds.
pub const LATE: f64 = 0.1;
/// The target for pitch, in cents.
pub const PITCH: f64 = 1.0;
/// The target for noise, in dB.
pub const NOISE: f64 = -90.0;
/// The target for the slowest block, as a share of its deadline.
pub const SLOW: f64 = 0.1;

pub fn db(level: f64) -> f64 {
    20.0 * level.log10()
}

pub fn level(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0)
}

/// A number of milliseconds, in whole frames.
pub fn ms(rate: u32, milliseconds: f64) -> usize {
    (milliseconds * f64::from(rate) / 1000.0).round() as usize
}

/// A sound from a formula: left and right at a time in seconds.
pub fn sound(rate: u32, frames: usize, formula: impl Fn(f64) -> [f64; 2]) -> Vec<Frame> {
    (0..frames).map(|i| formula(i as f64 / f64::from(rate)).map(|n| n as f32)).collect()
}

/// A pure note, with right a quarter of a turn behind left.
pub fn tone(rate: u32, frames: usize, hz: f64, level: f64) -> Vec<Frame> {
    sound(rate, frames, |t| [level * (TAU * hz * t).sin(), level * (TAU * hz * t - TAU / 4.0).sin()])
}

/// Low music, all below 200 Hz. It peaks below 0.9.
pub fn low(rate: u32, frames: usize) -> Vec<Frame> {
    sound(rate, frames, |t| {
        let at = |hz: f64, turn: f64| (TAU * (hz * t + turn)).sin();
        [
            0.4 * at(55.0, 0.1) + 0.25 * at(82.5, 0.3) + 0.2 * at(131.0, 0.7),
            0.4 * at(55.0, 0.4) + 0.25 * at(98.0, 0.2) + 0.2 * at(147.0, 0.9),
        ]
    })
}

pub fn mix(a: &[Frame], b: &[Frame]) -> Vec<Frame> {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(a, b)| [a[0] + b[0], a[1] + b[1]]).collect()
}

/// The part of a sound that is on one side only: 0 is left, 1 is right.
pub fn only(side: usize, sound: &[Frame]) -> Vec<Frame> {
    sound
        .iter()
        .map(|f| {
            let mut one = SILENCE;
            one[side] = f[side];
            one
        })
        .collect()
}

/// A jump up by `height` on both sides, from frame `at` on.
pub fn step(frames: usize, at: usize, height: f32) -> Vec<Frame> {
    (0..frames).map(|i| if i < at { SILENCE } else { [height, height] }).collect()
}

/// A short whistle around frame `at`: 4 ms long, with soft ends, and its middle 2 ms at full `level`.
/// Its loudest moment above 3 kHz is `level`, however that is measured.
pub fn whistle(rate: u32, frames: usize, at: usize, hz: f64, level: f64) -> Vec<Frame> {
    let middle = at as f64 / f64::from(rate);
    sound(rate, frames, |t| {
        let away = (t - middle).abs();
        let soft = ((0.002 - away) / 0.001).clamp(0.0, 1.0);
        let n = level * (0.5 - 0.5 * (TAU / 2.0 * soft).cos()) * (TAU * hz * (t - middle)).cos();
        [n, n]
    })
}

/// Random numbers that are the same on every run and every machine.
pub struct Random(pub u64);

impl Random {
    pub fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut n = self.0;
        n = (n ^ (n >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        n = (n ^ (n >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        n ^ (n >> 31)
    }

    /// Below `end`.
    pub fn below(&mut self, end: u64) -> u64 {
        self.draw() % end
    }

    /// Between -1 and 1.
    pub fn number(&mut self) -> f64 {
        (self.draw() >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
    }
}

/// Hiss, different on both sides. `average` is its average level (the root of the mean square).
pub fn hiss(frames: usize, average: f64, seed: u64) -> Vec<Frame> {
    let mut random = Random(seed);
    // Numbers spread evenly between -1 and 1 have an average level of 1 over the square root of 3.
    let peak = average * 3.0_f64.sqrt();
    (0..frames).map(|_| [(peak * random.number()) as f32, (peak * random.number()) as f32]).collect()
}

/// The loudest number above 3 kHz, in dB, by a slow filter of our own. What is close to the ends isn't looked at.
/// Below 400 Hz it lets nothing through, down to -140 dB.
pub fn above_3k(sound: &[Frame], rate: u32) -> f64 {
    let half = (0.0035 * f64::from(rate)) as i64;
    let cut = 1700.0 / f64::from(rate);
    let filter: Vec<f64> = (-half..=half)
        .map(|i| {
            let i = i as f64;
            let low = if i == 0.0 { 2.0 * cut } else { (TAU * cut * i).sin() / (TAU / 2.0 * i) };
            let edge = (1.0 - (i / half as f64).powi(2)).max(0.0).sqrt();
            low * bessel(15.0 * edge) / bessel(15.0)
        })
        .collect();
    // The filter must be blind to a steady level, so its sum is made exact.
    let sum: f64 = filter.iter().sum();
    let mut loudest = 0.0_f64;
    for around in sound.windows(filter.len()) {
        let middle = around[half as usize];
        for side in 0..2 {
            let low: f64 = around.iter().zip(&filter).map(|(f, w)| f64::from(f[side]) * w / sum).sum();
            loudest = loudest.max((f64::from(middle[side]) - low).abs());
        }
    }
    db(loudest)
}

/// The function in the window of [`above_3k`]: a series that ends quickly.
fn bessel(x: f64) -> f64 {
    let mut term = 1.0;
    let mut sum = 1.0;
    for k in 1..60 {
        term *= (x / 2.0 / f64::from(k)).powi(2);
        sum += term;
    }
    sum
}

/// Runs `work` and gives the message of its panic, or `None` when it didn't panic.
pub fn panic_of<T>(work: impl FnOnce() -> T) -> Option<String> {
    let error: Box<dyn Any + Send> = catch_unwind(AssertUnwindSafe(work)).err()?;
    let text = error.downcast_ref::<String>().cloned();
    Some(text.or_else(|| error.downcast_ref::<&str>().map(|s| (*s).to_string())).unwrap_or_default())
}
