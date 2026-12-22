//! Extra edges in a join compared with both places played straight.
//! Mono, 44.1 kHz. See notes/02-loop-blend.md for the assumptions and units.

use super::fft::{Complex, fft_in_place};
use std::f64::consts::TAU;

const N: usize = 2048;
const HOP: usize = 220;
const EDGES: [usize; 24] = [
    100, 200, 300, 400, 510, 630, 770, 920, 1080, 1270, 1480, 1720, 2000, 2320, 2700, 3150, 3700, 4400, 5300, 6400,
    7700, 9500, 12000, 15500,
];
type Bands = [f64; EDGES.len() + 1];

#[derive(Default, Debug, Copy, Clone)]
pub struct Change {
    /// Largest excess over the local mask, in dB.
    pub added: f64,
    /// Largest dip or bump outside both original levels, in dB.
    pub level: f64,
    /// Excess between 100 and 3000 Hz, as a fraction of the original power.
    pub thump: f64,
    /// Extra loss of band amplitude in 10 ms, relative to the original level.
    pub cut: f64,
}

impl Change {
    /// A lab ranking, not a threshold for hearing a fault.
    pub fn score(self) -> f64 {
        self.added / 10.0 + self.level / 3.0 + self.thump.sqrt() / 0.1 + self.cut / 0.25
    }
}

#[derive(Default)]
struct Slice {
    power: Bands,
    mid: f64,
    level: f64,
}

fn analyse(sound: &[f32]) -> Vec<Slice> {
    let window: [f64; N] = std::array::from_fn(|i| {
        let x = TAU * i as f64 / N as f64;
        (0.42 - 0.5 * x.cos() + 0.08 * (2.0 * x).cos()) / N as f64
    });
    let mut fft = [Complex::default(); N];
    sound
        .windows(N)
        .step_by(HOP)
        .map(|samples| {
            for ((bin, x), w) in fft.iter_mut().zip(samples).zip(&window) {
                *bin = Complex::new(f64::from(*x) * w, 0.0);
            }
            fft_in_place(&mut fft, false);
            let mut slice = Slice::default();
            let mut band = 0;
            for (i, bin) in fft[..N / 2].iter().enumerate() {
                let hz = i * 44100 / N;
                if band < EDGES.len() && hz >= EDGES[band] {
                    band += 1;
                }
                let power = bin.norm_sq() * (2.0 / 0.3046);
                slice.power[band] += power;
                if (100..3000).contains(&hz) {
                    slice.mid += power;
                }
                slice.level += power;
            }
            slice
        })
        .collect()
}

/// Cache the two uncut recordings when testing several blends at the same place.
pub struct Reference {
    old: Vec<Slice>,
    new: Vec<Slice>,
    masks: Vec<Bands>,
    frames: usize,
}

impl Reference {
    /// The two places must line up in time and include at least 35 ms either side of the blend.
    pub fn new(old: &[f32], new: &[f32]) -> Self {
        let frames = old.len();
        assert_eq!(frames, new.len());
        assert!(frames >= N + 2 * HOP);
        let old = analyse(old);
        let new = analyse(new);
        let louder = |i: usize, k: usize| old[i].power[k].max(new[i].power[k]);
        let masks = (0..old.len())
            .map(|i| {
                std::array::from_fn(|k| {
                    let mut mask = louder(i, k);
                    if k > 0 {
                        mask += 0.1 * louder(i, k - 1);
                    }
                    if k < EDGES.len() {
                        mask += 0.01 * louder(i, k + 1);
                    }
                    if i >= 2 {
                        mask += 0.2 * louder(i - 2, k);
                    }
                    if i + 1 < old.len() {
                        mask += 0.05 * louder(i + 1, k);
                    }
                    0.01 * mask + 1e-9
                })
            })
            .collect();
        Self { old, new, masks, frames }
    }

    pub fn compare(&self, joined: &[f32]) -> Change {
        assert_eq!(joined.len(), self.frames);
        let output = analyse(joined);
        let mut change = Change::default();
        for (i, y) in output.iter().enumerate() {
            let (a, b) = (&self.old[i], &self.new[i]);
            let high = a.level.max(b.level);
            let low = a.level.min(b.level);
            let ratio = (y.level + 1e-9) / (y.level.clamp(low, high) + 1e-9);
            change.level = change.level.max(10.0 * ratio.log10().abs());
            // Even identical bars can gain a few rounding bits when multiplied and added in f32.
            let excess = (y.mid - a.mid.max(b.mid)) / (high + 1e-9);
            if excess > 4.0 * f64::from(f32::EPSILON) {
                change.thump = change.thump.max(excess);
            }
            for k in 0..y.power.len() {
                let extra = (y.power[k].sqrt() - a.power[k].max(b.power[k]).sqrt()).max(0.0);
                change.added = change.added.max(10.0 * (1.0 + extra * extra / self.masks[i][k]).log10());
                if i >= 2 {
                    let fall = |s: &[Slice]| s[i - 2].power[k].sqrt() - s[i].power[k].sqrt();
                    let lost = fall(&output) - fall(&self.old).max(fall(&self.new)).max(0.0);
                    let before = self.old[i - 2].level.max(self.new[i - 2].level);
                    change.cut = change.cut.max(lost / (before + 1e-9).sqrt());
                }
            }
        }
        change
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_a_cut_even_when_a_short_fade_removes_the_click() {
        let n = 4410;
        let old: Vec<_> = (0..2 * n).map(|i| (TAU * 55.0 * i as f64 / 44100.0).cos() as f32).collect();
        let new: Vec<_> = old.iter().map(|x| -x).collect();
        let reference = Reference::new(&old, &new);
        assert_eq!(reference.compare(&old).score(), 0.0);
        let join = |frames| {
            let mut y = old.clone();
            y[n..].copy_from_slice(&new[n..]);
            for (i, gain) in deck_core::rise(frames).iter().enumerate() {
                y[n - frames + i] *= 1.0 - 2.0 * gain;
            }
            reference.compare(&y)
        };
        let (hard, short, long) = (join(0), join(88), join(1323));
        assert!(hard.added > short.added && short.added > long.added);
        assert!(hard.thump > long.thump && long.level > 1.0);
        assert!(hard.score() > short.score() && short.score() > long.score());
    }

    #[test]
    fn a_sustained_note_disappears_faster_than_in_either_place() {
        let tone: Vec<_> = (0..8820).map(|i| (TAU * 440.0 * i as f64 / 44100.0).sin() as f32).collect();
        let silent = vec![0.0; tone.len()];
        let reference = Reference::new(&tone, &silent);
        let mut joined = tone;
        joined[4410..].fill(0.0);
        assert!(reference.compare(&joined).cut > 0.3);
    }
}
