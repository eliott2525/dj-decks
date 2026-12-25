//! Splits a sound into frequencies.

use std::f64::consts::{PI, TAU};

/// A volume and a phase, as one number with two parts.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub fn turned(volume: f64, angle: f64) -> Self {
        Self { re: volume * angle.cos(), im: volume * angle.sin() }
    }
    pub fn volume(self) -> f64 {
        self.re.hypot(self.im)
    }
    /// From minus half a turn to half a turn, in radians.
    pub fn angle(self) -> f64 {
        self.im.atan2(self.re)
    }
    fn times(self, o: Self) -> Self {
        Self { re: self.re * o.re - self.im * o.im, im: self.re * o.im + self.im * o.re }
    }
}

/// How much of one frequency is in a sound, counted from its first number. For the answer to an impulse this is the exact
/// volume and phase at `hz`, between the usual places of a Fourier transform too.
pub fn one(sound: impl Iterator<Item = f64>, hz: f64, rate: u32) -> Complex {
    let turn = -TAU * hz / f64::from(rate);
    let by = Complex::turned(1.0, turn);
    let (mut sum, mut now) = (Complex::default(), Complex::turned(1.0, 0.0));
    for (i, x) in sound.enumerate() {
        // The product drifts a little, so it starts again from the exact angle now and then.
        if i % 1024 == 0 {
            now = Complex::turned(1.0, (turn * i as f64) % TAU);
        }
        sum = Complex { re: sum.re + x * now.re, im: sum.im + x * now.im };
        now = now.times(by);
    }
    sum
}

/// All frequencies at once. The length must be a power of two.
pub fn all(sound: &mut [Complex]) {
    let n = sound.len();
    assert!(n.is_power_of_two());
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = if bits == 0 { 0 } else { i.reverse_bits() >> (usize::BITS - bits) };
        if i < j {
            sound.swap(i, j);
        }
    }
    let mut length = 2;
    while length <= n {
        let turns: Vec<Complex> =
            (0..length / 2).map(|k| Complex::turned(1.0, -TAU * k as f64 / length as f64)).collect();
        for piece in sound.chunks_exact_mut(length) {
            let (low, high) = piece.split_at_mut(length / 2);
            for ((a, b), &t) in low.iter_mut().zip(high).zip(&turns) {
                let (x, y) = (*a, t.times(*b));
                *a = Complex { re: x.re + y.re, im: x.im + y.im };
                *b = Complex { re: x.re - y.re, im: x.im - y.im };
            }
        }
        length *= 2;
    }
}

/// The energy at each frequency from 0 to half the rate, with a soft start and end (Hann). One place is `rate / length` Hz
/// wide, and the length is the next power of two.
pub fn energy(sound: &[f64]) -> Vec<f64> {
    let n = sound.len();
    let mut x: Vec<Complex> = sound
        .iter()
        .enumerate()
        .map(|(i, &s)| Complex { re: s * (PI * (i as f64 + 0.5) / n as f64).sin().powi(2), im: 0.0 })
        .collect();
    x.resize(n.next_power_of_two(), Complex::default());
    all(&mut x);
    x[..=x.len() / 2].iter().map(|c| c.re * c.re + c.im * c.im).collect()
}

/// Keeps what is around `hz`, one octave wide, with 12 dB per octave on each side. It is the usual band filter, twice.
pub fn octave(sound: &[f64], hz: f64, rate: u32) -> Vec<f64> {
    let w = TAU * hz / f64::from(rate);
    let alpha = w.sin() / (2.0 * std::f64::consts::SQRT_2);
    let (b, a1, a2) = (alpha / (1.0 + alpha), -2.0 * w.cos() / (1.0 + alpha), (1.0 - alpha) / (1.0 + alpha));
    let mut out = sound.to_vec();
    for _ in 0..2 {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for s in &mut out {
            let y = b * (*s - x2) - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, *s, y1, y);
            *s = y;
        }
    }
    out
}
