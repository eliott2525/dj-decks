//! How loud the track is, millisecond by millisecond.

use deck_core::{CHUNK, SILENCE, Track};
use std::f64::consts::{FRAC_1_SQRT_2, TAU};

/// Only the lowest sounds: the body of a kick, and the bass.
const LOW_HZ: f64 = 150.0;
/// Low enough to leave out hats and most of a voice, high enough to keep the sharp start of a kick.
const DRUMS_HZ: f64 = 800.0;
/// The click of a kick and the noise of a snare are below this. Hats are above.
const CLICK_HZ: f64 = 4000.0;

/// The loudness in steps of about 1 ms, over four ranges of notes. Each number is the root of the mean square.
pub struct Loudness {
    /// Steps per second. Close to 1000, and exact: a step is a whole number of frames.
    pub rate: f64,
    pub low: Vec<f32>,
    pub drums: Vec<f32>,
    pub click: Vec<f32>,
    pub full: Vec<f32>,
    /// The lowest sounds as a wave: the average of each step.
    pub wave: Vec<f32>,
}

impl Loudness {
    /// Reads the track once, from start to end.
    pub fn of(track: &Track) -> Loudness {
        let file_rate = f64::from(track.rate());
        // A file at 96 or 192 kHz holds nothing more about beats, and would take two or four times as long.
        let together = (track.rate() / 44_100).max(1) as usize;
        let rate = file_rate / together as f64;
        let in_step = (rate / 1000.0).round().max(1.0) as usize;
        let mut low = LowPass::new(LOW_HZ, rate);
        let mut drums = LowPass::new(DRUMS_HZ, rate);
        let mut click = LowPass::new(CLICK_HZ, rate);

        let frames = track.decoded();
        let steps = frames as usize / (together * in_step);
        let mut out = Loudness {
            rate: rate / in_step as f64,
            low: Vec::with_capacity(steps),
            drums: Vec::with_capacity(steps),
            click: Vec::with_capacity(steps),
            full: Vec::with_capacity(steps),
            wave: Vec::with_capacity(steps),
        };
        let mut sums = [0.0_f64; 5];
        let (mut sample, mut in_sample, mut samples) = (0.0_f64, 0, 0);
        let mut piece = vec![SILENCE; CHUNK];
        let mut place = 0;
        while place < frames {
            let now = (frames - place).min(CHUNK as u64) as usize;
            track.read(place as i64, &mut piece[..now]);
            place += now as u64;
            for frame in &piece[..now] {
                sample += f64::from(frame[0]) + f64::from(frame[1]);
                in_sample += 1;
                if in_sample < together {
                    continue;
                }
                let x = sample / (2 * together) as f64;
                (sample, in_sample) = (0.0, 0);
                let (l, d, c) = (low.next(x), drums.next(x), click.next(x));
                for (sum, x) in sums.iter_mut().zip([l * l, d * d, c * c, x * x, l]) {
                    *sum += x;
                }
                samples += 1;
                if samples == in_step {
                    let root = |sum: f64| (sum / in_step as f64).sqrt() as f32;
                    out.low.push(root(sums[0]));
                    out.drums.push(root(sums[1]));
                    out.click.push(root(sums[2]));
                    out.full.push(root(sums[3]));
                    out.wave.push((sums[4] / in_step as f64) as f32);
                    (sums, samples) = ([0.0; 5], 0);
                }
            }
        }
        out
    }
}

/// Lets through what is below a note: a Butterworth filter of the second order.
struct LowPass {
    b: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl LowPass {
    fn new(hz: f64, rate: f64) -> LowPass {
        let (sin, cos) = (TAU * (hz / rate).min(0.45)).sin_cos();
        let alpha = sin * FRAC_1_SQRT_2;
        let a0 = 1.0 + alpha;
        LowPass { b: (1.0 - cos) / 2.0 / a0, a1: -2.0 * cos / a0, a2: (1.0 - alpha) / a0, z1: 0.0, z2: 0.0 }
    }

    fn next(&mut self, x: f64) -> f64 {
        // The tiny number keeps silence away from the numbers that a processor calculates 40 times slower.
        let x = self.b * x + 1e-24;
        let y = x + self.z1;
        self.z1 = 2.0 * x - self.a1 * y + self.z2;
        self.z2 = x - self.a2 * y;
        y
    }
}
