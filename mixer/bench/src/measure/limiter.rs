//! What the limiter does to a sound that is too loud.

use super::{open_with, through};
use crate::Mix;
use mixer_core::{Control, Frame};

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
