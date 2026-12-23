//! Which steady tempos could fit: a first look, close but not exact.

use crate::loudness::Loudness;
use std::f64::consts::TAU;

/// Steps of 1 ms that make one step of the curve below.
const TOGETHER: usize = 10;
/// The longest list for the Fourier transform. Even the longest track that fits in memory is shorter.
const LONGEST: usize = 1 << 22;

/// The tempos in `from..to`, in beats per minute, that fit the rises of the whole track best. The best one comes first.
pub fn likely(rises: &Rises, from: f64, to: f64, count: usize) -> Vec<f64> {
    // Four times as long as the track, so that no peak falls between two results.
    let size = (4 * rises.list.len()).next_power_of_two().min(LONGEST);
    let mut all = strengths(rises.list.iter().copied(), size, rises.rate, from, to);
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut best: Vec<f64> = Vec::new();
    for (_, bpm) in all {
        if best.iter().all(|b| (b / bpm - 1.0).abs() > 0.004) {
            best.push(bpm);
            if best.len() == count {
                break;
            }
        }
    }
    best
}

/// How much better another tempo fits than this one, in the worst part of the track. It is the logarithm of how many
/// times better, and at least 0.
pub fn another(rises: &Rises, bpm: f64, from: f64) -> f64 {
    /// About 20 seconds: short enough for a part that lasts 25, long enough to tell two tempos apart.
    const PART: usize = 2048;
    const STEP: usize = PART / 4;
    /// In such a short part, tempos this close look the same.
    const NEAR: f64 = 0.025;
    // Each part begins and ends softly. With hard ends, a strong tempo also shows up at other tempos.
    let soft: Vec<f64> = (0..PART).map(|i| (TAU / 2.0 * i as f64 / PART as f64).sin().powi(2)).collect();
    let parts: Vec<f64> = rises
        .list
        .windows(PART)
        .step_by(STEP)
        .map(|part| {
            let mean = part.iter().sum::<f64>() / PART as f64;
            let part = part.iter().zip(&soft).map(|(x, soft)| (x - mean) * soft);
            let (mut ours, mut other) = (1e-9_f64, 1e-9_f64);
            for (strength, tempo) in strengths(part, 4 * PART, rises.rate, from, 2.0 * from) {
                // The same beats also fit half and twice the tempo.
                let same = [0.5, 1.0, 2.0].iter().any(|x| (tempo / (bpm * x) - 1.0).abs() < NEAR);
                let best = if same { &mut ours } else { &mut other };
                *best = best.max(strength);
            }
            (other / ours).ln()
        })
        .collect();
    // Two in a row, because a short fill can do anything.
    parts.windows(2).map(|two| two[0].min(two[1])).fold(0.0, f64::max)
}

/// How well each tempo in `from..to` fits these rises. `size` is the length for the Fourier transform.
fn strengths(rises: impl Iterator<Item = f64>, size: usize, rate: f64, from: f64, to: f64) -> Vec<(f64, f64)> {
    let mut list: Vec<[f64; 2]> = rises.take(size).map(|x| [x, 0.0]).collect();
    list.resize(size, [0.0, 0.0]);
    fourier(&mut list);

    let strength = |at: f64| {
        let i = at.round() as usize;
        list.get(i).map_or(0.0, |[a, b]| a.hypot(*b))
    };
    // A beat also has a rise on its half and on its quarters, so a tempo counts together with twice and four times
    // itself.
    let step = rate * 60.0 / size as f64;
    let fits = |i: usize| {
        let i = i as f64 / 4.0;
        strength(i) + 0.5 * strength(2.0 * i) + 0.5 * strength(4.0 * i)
    };
    let (first, last) = ((4.0 * from / step).ceil() as usize, (4.0 * to / step).floor() as usize);
    (first..=last).map(|i| (fits(i), i as f64 / 4.0 * step)).collect()
}

/// How much louder it gets at each moment of a track.
pub struct Rises {
    list: Vec<f64>,
    /// Moments per second.
    rate: f64,
}

impl Rises {
    pub fn of(sound: &Loudness) -> Rises {
        Rises { list: rises(sound), rate: sound.rate / TOGETHER as f64 }
    }
}

/// How much louder it gets at each moment, in the bass and in the whole sound together. The ear and a beat both work
/// with "how many times louder", so it is a logarithm.
fn rises(sound: &Loudness) -> Vec<f64> {
    let mut out = vec![0.0; sound.full.len() / TOGETHER];
    for band in [&sound.low, &sound.full] {
        let power: Vec<f64> = band
            .as_chunks::<TOGETHER>()
            .0
            .iter()
            .map(|c| c.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / TOGETHER as f64)
            .collect();
        let usual = (power.iter().sum::<f64>() / power.len().max(1) as f64).sqrt().max(1e-12);
        let loud: Vec<f64> = power.iter().map(|p| (10.0 * p.sqrt() / usual).ln_1p()).collect();
        let rise: Vec<f64> =
            (0..loud.len()).map(|i| if i < 2 { 0.0 } else { (loud[i] - loud[i - 2]).max(0.0) }).collect();
        let mean = rise.iter().sum::<f64>() / rise.len().max(1) as f64;
        let spread = (rise.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / rise.len().max(1) as f64).sqrt();
        for (to, x) in out.iter_mut().zip(&rise) {
            *to += (x - mean) / spread.max(1e-9);
        }
    }
    out
}

/// The Fourier transform, in place. The length must be a power of two.
fn fourier(list: &mut [[f64; 2]]) {
    let n = list.len();
    if n < 2 {
        return;
    }
    let shift = usize::BITS - n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> shift;
        if i < j {
            list.swap(i, j);
        }
    }
    let turns: Vec<[f64; 2]> = (0..n / 2)
        .map(|i| {
            let (sin, cos) = (-TAU * i as f64 / n as f64).sin_cos();
            [cos, sin]
        })
        .collect();
    let mut half = 1;
    while half < n {
        let stride = n / (2 * half);
        for block in list.chunks_exact_mut(2 * half) {
            let (left, right) = block.split_at_mut(half);
            for (k, (a, b)) in left.iter_mut().zip(right).enumerate() {
                let [c, s] = turns[k * stride];
                let turned = [b[0] * c - b[1] * s, b[0] * s + b[1] * c];
                *b = [a[0] - turned[0], a[1] - turned[1]];
                *a = [a[0] + turned[0], a[1] + turned[1]];
            }
        }
        half *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fourier_transform_finds_a_wave() {
        let mut list: Vec<[f64; 2]> = (0..64).map(|i| [(TAU * 5.0 * i as f64 / 64.0).cos(), 0.0]).collect();
        fourier(&mut list);
        for (i, [a, b]) in list.iter().enumerate() {
            let expected = if i == 5 || i == 59 { 32.0 } else { 0.0 };
            assert!((a.hypot(*b) - expected).abs() < 1e-9, "{i}: {a} {b}");
        }
    }

    #[test]
    fn another_tempo_in_a_part_of_the_track() {
        // The last 30 of 200 seconds have another tempo.
        let rises = |last: f64| {
            let mut list = vec![0.0; 20_000];
            for (from, to, bpm) in [(0.0, 170.0, 120.0), (170.0, 200.0, last)] {
                let beats = (to - from) / 60.0 * bpm;
                (0..beats as usize).for_each(|n| list[((from + n as f64 * 60.0 / bpm) * 100.0) as usize] = 1.0);
            }
            Rises { list, rate: 100.0 }
        };
        let [same, faster] = [120.0, 129.0].map(|last| another(&rises(last), 120.0, 90.0));
        assert!(same < 0.5 && faster > 1.5, "{same} {faster}");
    }
}
