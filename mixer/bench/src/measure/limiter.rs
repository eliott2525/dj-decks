//! What the limiter does to a sound that is too loud.

use super::{open, open_with, through};
use crate::Mix;
use mixer_core::{CEILING, Control, Frame};

/// The volume that the limiter gives to each frame. The loud sound goes in on the left. On the right goes a number that never
/// changes, far too quiet to matter. Both sides get the same volume, so the right side shows it.
pub struct Held {
    pub volume: Vec<f64>,
    /// What came out, both sides, doubled as always.
    pub out: Vec<Frame>,
}

pub fn held(mix: &mut impl Mix, places: &[(Control, f64)], loud: &[f32]) -> Held {
    const QUIET: f32 = 1.0 / 1024.0;
    let sound: Vec<Frame> = loud.iter().map(|&x| [x, QUIET]).collect();
    let out = through(mix, &open_with(places), &sound).room;
    let volume = out.iter().map(|x| f64::from(x[1]) / f64::from(QUIET)).collect();
    Held { volume, out }
}

/// A bass note with an overtone, almost 6 dB too loud. One side of such a wave is higher than the other, so a loud peak comes only
/// once in a whole wave, and the volume must stay down until the next one. The overtone is `times` as high and `loud` as loud,
/// and starts a quarter of its wave later. Behind the limiter it must be the same wave, only quieter. Gives how loud the rest
/// is, in dB below the note.
pub fn overtone(mix: &mut impl Mix, hz: f64, times: f64, loud: f64) -> f64 {
    let rate = mix.rate() as usize;
    let wave = |i: usize| {
        let turns = std::f64::consts::TAU * hz * i as f64 / rate as f64;
        turns.sin() + loud * (times * turns + std::f64::consts::FRAC_PI_2).sin()
    };
    let most = (0..rate).map(wave).fold(0.0, |m: f64, x| m.max(x.abs()));
    let level = 3.9 * f64::from(CEILING) / most;
    let sound: Vec<Frame> = (0..2 * rate).map(|i| [(level * wave(i)) as f32; 2]).collect();
    let out = through(mix, &open(), &sound).room;
    let pairs = || out.iter().zip(&sound).skip(rate).map(|(o, s)| (f64::from(o[0]), f64::from(s[0])));
    let volume = pairs().map(|(o, s)| o * s).sum::<f64>() / pairs().map(|(_, s)| s * s).sum::<f64>();
    let rest = pairs().map(|(o, s)| (o - volume * s).powi(2)).sum::<f64>();
    10.0 * (rest / pairs().map(|(o, _)| o * o).sum::<f64>()).log10()
}

/// The peak of the wave between the numbers, found by drawing seven more numbers between every two.
pub fn true_peak(sound: &[f64]) -> f64 {
    const REACH: isize = 24;
    let mut most: f64 = 0.0;
    for part in 0..8 {
        let shift = f64::from(part) / 8.0;
        let taps: Vec<f64> = (-REACH + 1..=REACH)
            .map(|k| {
                let x = k as f64 - shift;
                let wave = if x == 0.0 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
                wave * (std::f64::consts::FRAC_PI_2 * x / REACH as f64).cos().powi(2)
            })
            .collect();
        for w in sound.windows(taps.len()) {
            most = most.max(w.iter().zip(&taps).map(|(a, b)| a * b).sum::<f64>().abs());
        }
    }
    most
}
