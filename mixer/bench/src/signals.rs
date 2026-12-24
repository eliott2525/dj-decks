//! Sounds that are made to be measured. Always the same ones, on every run.

use mixer_core::{Frame, SILENCE};
use std::f64::consts::TAU;

/// Nothing.
pub fn silence(frames: usize) -> Vec<Frame> {
    vec![SILENCE; frames]
}

/// A single note, the same on both sides. `level` is its peak: 1.0 is full volume. It starts at 0 and rises in 5 ms, so that
/// its start isn't a click.
pub fn note(hz: f64, level: f64, rate: u32, frames: usize) -> Vec<Frame> {
    let rise = (0.005 * f64::from(rate)) as usize;
    (0..frames)
        .map(|i| {
            let r = (i as f64 / rise as f64).min(1.0);
            let x = (level * r * r * (3.0 - 2.0 * r) * (TAU * hz * i as f64 / f64::from(rate)).sin()) as f32;
            [x, x]
        })
        .collect()
}

/// White noise, different on both sides, with peaks up to `level`. The same seed gives the same noise.
pub fn noise(seed: u64, level: f32, frames: usize) -> Vec<Frame> {
    let mut random = Random::new(seed);
    (0..frames).map(|_| [random.signed() * level, random.signed() * level]).collect()
}

/// One single number that isn't 0, at frame `place`.
pub fn impulse(level: f32, place: usize, frames: usize) -> Vec<Frame> {
    let mut sound = silence(frames);
    if let Some(x) = sound.get_mut(place) {
        *x = [level; 2];
    }
    sound
}

/// Numbers that look random, and are the same for the same seed.
#[derive(Debug, Clone)]
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed ^ 0x9e37_79b9_7f4a_7c15)
    }

    /// Any number of 64 bits (splitmix64, public domain).
    pub fn bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// From 0 up to, not including, 1.
    pub fn unit(&mut self) -> f32 {
        (self.bits() >> 40) as f32 / 16_777_216.0
    }

    /// From -1 up to, not including, 1.
    pub fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }

    /// From 0 up to, not including, `n`.
    pub fn below(&mut self, n: usize) -> usize {
        (self.bits() % n.max(1) as u64) as usize
    }
}
