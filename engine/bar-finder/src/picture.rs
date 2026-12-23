//! The picture of a sound that the model reads: how loud each of 128 ranges of notes is, 50 times a second.
//!
//! It must be made exactly as in the training of the model:
//! <https://github.com/CPJKU/beat_this/blob/main/beat_this/preprocessing.py>

use crate::resample::RATE;
use rustfft::{FftPlanner, num_complex::Complex};
use std::f64::consts::TAU;

/// Ranges of notes.
pub const BANDS: usize = 128;
/// Columns per second.
pub const PER_SECOND: f64 = 50.0;
/// Numbers of sound from one column to the next.
const STEP: usize = 441;
/// Numbers of sound that one column looks at.
const WINDOW: usize = 1024;
const LOWEST_HZ: f64 = 30.0;
const HIGHEST_HZ: f64 = 11_000.0;

pub struct Picture {
    /// One column after the other.
    data: Vec<f32>,
}

impl Picture {
    pub fn of(sound: &[f32]) -> Picture {
        let fft = FftPlanner::<f32>::new().plan_fft_forward(WINDOW);
        let shape: Vec<f32> =
            (0..WINDOW).map(|i| (0.5 - 0.5 * (TAU * i as f64 / WINDOW as f64).cos()) as f32).collect();
        let bands = bands();
        // The first column is centred on the first number. What is missing before it is the sound backwards, and the same
        // at the end.
        let last = sound.len() as i64 - 1;
        let get = |i: i64| {
            let i = if i < 0 {
                -i
            } else if i > last {
                2 * last - i
            } else {
                i
            };
            usize::try_from(i).ok().and_then(|i| sound.get(i)).copied().unwrap_or(0.0)
        };
        let columns = if sound.is_empty() { 0 } else { 1 + sound.len() / STEP };
        let mut data = Vec::with_capacity(columns * BANDS);
        let mut work = vec![Complex::new(0.0_f32, 0.0); WINDOW];
        for column in 0..columns {
            let start = (column * STEP) as i64 - WINDOW as i64 / 2;
            for (i, (to, w)) in work.iter_mut().zip(&shape).enumerate() {
                *to = Complex::new(get(start + i as i64) * w, 0.0);
            }
            fft.process(&mut work);
            data.extend(bands.iter().map(|(from, weights)| {
                let loud: f32 = work[*from..].iter().zip(weights).map(|(x, w)| x.norm() * w).sum();
                (1000.0 * loud / (WINDOW as f32).sqrt()).ln_1p()
            }));
        }
        Picture { data }
    }

    pub fn columns(&self) -> usize {
        self.data.len() / BANDS
    }

    /// `count` columns from column `start` on. Outside of the track there is silence.
    pub fn piece(&self, start: i64, count: usize) -> Vec<f32> {
        let mut out = vec![0.0; count * BANDS];
        for (i, to) in out.as_chunks_mut::<BANDS>().0.iter_mut().enumerate() {
            let column = usize::try_from(start + i as i64).ok();
            if let Some(from) = column.and_then(|c| self.data.get(c * BANDS..(c + 1) * BANDS)) {
                to.copy_from_slice(from);
            }
        }
        out
    }
}

/// For each range of notes, the first number of the Fourier transform in it, and how much this and the next ones count.
fn bands() -> Vec<(usize, Vec<f32>)> {
    let (low, high) = (height(LOWEST_HZ), height(HIGHEST_HZ));
    let edges: Vec<f64> = (0..BANDS + 2).map(|i| hz(low + (high - low) * i as f64 / (BANDS + 1) as f64)).collect();
    let step = f64::from(RATE) / WINDOW as f64;
    edges
        .windows(3)
        .map(|e| {
            let weight = |i: usize| {
                let x = i as f64 * step;
                ((x - e[0]) / (e[1] - e[0])).min((e[2] - x) / (e[2] - e[1])).max(0.0) as f32
            };
            let from = (e[0] / step).ceil() as usize;
            (from, (from..=(e[2] / step) as usize).map(weight).collect())
        })
        .collect()
}

/// The height of a note as the ear hears it (the "mel scale" of Slaney): even steps up to 1000 Hz, then even ratios.
fn height(hz: f64) -> f64 {
    if hz < 1000.0 { hz * 3.0 / 200.0 } else { 15.0 + (hz / 1000.0).ln() * 27.0 / 6.4_f64.ln() }
}

fn hz(height: f64) -> f64 {
    if height < 15.0 { height * 200.0 / 3.0 } else { 1000.0 * (6.4_f64.ln() * (height - 15.0) / 27.0).exp() }
}
