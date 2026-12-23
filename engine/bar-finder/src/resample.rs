//! Changes a track into the sound that the model knows: one channel, 22,050 numbers a second.

use deck_core::{CHUNK, SILENCE, Track};
use std::f64::consts::PI;

/// Numbers per second.
pub const RATE: u32 = 22_050;
/// How many waves of the filter are on each side. More is sharper and slower. The model hardly listens to the highest
/// notes, so this is enough.
const WAVES: f64 = 12.0;

/// The whole track in one channel, at [`RATE`].
pub fn mono(track: &Track) -> Vec<f32> {
    let mut all = Vec::with_capacity(track.decoded() as usize);
    let mut piece = vec![SILENCE; CHUNK];
    let mut place = 0;
    while place < track.decoded() {
        let now = (track.decoded() - place).min(CHUNK as u64) as usize;
        track.read(place as i64, &mut piece[..now]);
        all.extend(piece[..now].iter().map(|f| (f[0] + f[1]) / 2.0));
        place += now as u64;
    }
    if track.rate() == RATE { all } else { change(&all, track.rate()) }
}

/// Every new number is a weighted sum of the old ones around it. The weights only depend on where it lies between two old
/// numbers, and there are few such places.
fn change(from: &[f32], rate: u32) -> Vec<f32> {
    let common = divisor(rate, RATE);
    let (up, down) = ((RATE / common) as usize, (rate / common) as usize);
    // What is too high for the lower of the two rates must go, or it comes back as a wrong note.
    let keep = (f64::from(RATE) / f64::from(rate)).min(1.0) * 0.95;
    let side = (WAVES / keep).ceil() as usize;
    let weights: Vec<Vec<f32>> = (0..up)
        .map(|part| {
            let list: Vec<f64> = (0..2 * side)
                .map(|i| {
                    let x = i as f64 - (side as f64 - 1.0) - part as f64 / up as f64;
                    let wave = if x.abs() < 1e-9 { 1.0 } else { (PI * x * keep).sin() / (PI * x * keep) };
                    wave * (0.5 + 0.5 * (PI * x / side as f64).cos())
                })
                .collect();
            let sum: f64 = list.iter().sum();
            list.iter().map(|w| (w / sum) as f32).collect()
        })
        .collect();
    let count = (from.len() * up).div_ceil(down);
    (0..count)
        .map(|n| {
            let (at, part) = (n * down / up, n * down % up);
            let weights = &weights[part];
            let start = at as i64 - (side as i64 - 1);
            if start >= 0
                && let Some(old) = from.get(start as usize..start as usize + 2 * side)
            {
                return old.iter().zip(weights).map(|(x, w)| x * w).sum();
            }
            let old = |i: usize| usize::try_from(start + i as i64).ok().and_then(|i| from.get(i)).copied();
            weights.iter().enumerate().map(|(i, w)| old(i).unwrap_or(0.0) * w).sum()
        })
        .collect()
}

fn divisor(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { divisor(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_keeps_its_height_and_its_place() {
        for rate in [44_100, 48_000, 96_000, 32_000, 11_025] {
            let note = |rate: u32| move |i: usize| (i as f64 / f64::from(rate) * 440.0 * 2.0 * PI).sin() as f32;
            let old: Vec<f32> = (0..rate as usize).map(note(rate)).collect();
            let new = change(&old, rate);
            assert!(new.len().abs_diff(RATE as usize) <= 1);
            for (i, x) in new.iter().enumerate().take(21_000).skip(1000) {
                assert!((x - note(RATE)(i)).abs() < 0.002, "{rate}: {i}");
            }
        }
    }

    #[test]
    fn a_note_too_high_for_the_new_rate_goes_away() {
        let old: Vec<f32> =
            (0..44_100).map(|i| (i as f32 * 15_000.0 / 44_100.0 * std::f32::consts::TAU).sin()).collect();
        assert!(change(&old, 44_100)[1000..21_000].iter().all(|x| x.abs() < 0.01));
    }
}
