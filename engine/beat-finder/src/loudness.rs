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

    /// Takes away the silence before and after the music. It says nothing about the beats, and the same track with more
    /// of it must get the same grid. Gives the number of steps that are gone at the start.
    pub fn cut_silence(&mut self) -> usize {
        /// The first drum needs a moment before it.
        const KEEP: usize = 50;
        let least = 0.001 * self.full.iter().fold(0.0_f32, |a, b| a.max(*b));
        let first = self.full.iter().position(|x| *x > least).unwrap_or(0).saturating_sub(KEEP);
        let end = self.full.iter().rposition(|x| *x > least).map_or(0, |last| last + 1);
        for list in [&mut self.low, &mut self.drums, &mut self.click, &mut self.full, &mut self.wave] {
            list.truncate(end);
            list.drain(..first);
        }
        first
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_around_the_music_is_cut() {
        let list: Vec<f32> = [vec![0.0; 3000], vec![0.5; 100], vec![0.0; 10], vec![0.2; 100], vec![0.0; 2000]].concat();
        let [low, drums, click, full, wave] = [0; 5].map(|_| list.clone());
        let mut sound = Loudness { rate: 1000.0, low, drums, click, full, wave };
        assert_eq!(sound.cut_silence(), 2950);
        assert_eq!([sound.low.len(), sound.full.len(), sound.wave.len()], [260; 3]);
        assert_eq!(sound.cut_silence(), 0);
        // Only silence.
        sound.full.fill(0.0);
        assert_eq!((sound.cut_silence(), sound.full.len()), (0, 0));
    }
}
