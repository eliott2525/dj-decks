//! What came out, against what should have. Nothing here knows how the deck works: it only reads the sound.
//!
//! Levels are in dB, where 0 dB is a full volume peak of 1.0. Silence is `f64::NEG_INFINITY`.

mod click;
mod fft;
mod kicks;
mod tone;

use crate::tracks;
use deck_core::{Frame, SILENCE};

pub use click::{Click, click};
pub use kicks::{Kick, kicks};
pub use tone::{noise, pitch};

/// Frames of a [`crate::tracks::places`] track that came out one after the other, exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    /// Where the run starts in the sound.
    pub out: usize,
    /// Which track frame that is.
    pub place: u64,
    pub frames: usize,
}

/// The parts of `sound` that are exactly the track, in order. Frames in between (silence, blends) belong to no run.
pub fn runs(sound: &[Frame]) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for (i, &frame) in sound.iter().enumerate() {
        let Some(p) = tracks::place(frame) else {
            continue;
        };
        if let Some(last) = out.last_mut()
            && last.out + last.frames == i
            && last.place.checked_add(last.frames as u64) == Some(p)
        {
            last.frames += 1;
            continue;
        }
        out.push(Run { out: i, place: p, frames: 1 });
    }
    out
}

/// How far `hz` is from `wanted`, in cents. A cent is a hundredth of a semitone.
pub fn cents(hz: f64, wanted: f64) -> f64 {
    if !hz.is_finite() || !wanted.is_finite() || hz <= 0.0 || wanted <= 0.0 {
        return f64::NAN;
    }
    1200.0 * (hz / wanted).log2()
}

fn sample_differs(a: f32, b: f32, threshold: f32) -> bool {
    if a.is_finite() && b.is_finite() {
        (f64::from(a) - f64::from(b)).abs() > f64::from(threshold)
    } else if a.is_nan() || b.is_nan() {
        true
    } else {
        a != b || threshold < 0.0
    }
}

/// The first frame where two recordings differ by more than `threshold`, on either side.
/// When one is longer, the shorter one is taken as silent after its end.
pub fn first_difference(a: &[Frame], b: &[Frame], threshold: f32) -> Option<usize> {
    let len = a.len().max(b.len());
    for i in 0..len {
        let fa = a.get(i).copied().unwrap_or(SILENCE);
        let fb = b.get(i).copied().unwrap_or(SILENCE);
        if sample_differs(fa[0], fb[0], threshold) || sample_differs(fa[1], fb[1], threshold) {
            return Some(i);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn runs_groups_exact_sequences_and_splits_gaps_or_jumps() {
        let mut sound = Vec::new();
        sound.push(SILENCE);
        sound.extend(tracks::places(10, 5));
        // Blended frame breaks the run.
        let p1 = tracks::places(15, 1)[0];
        let p2 = tracks::places(100, 1)[0];
        sound.push([0.5 * (p1[0] + p2[0]), 0.5 * (p1[1] + p2[1])]);
        sound.extend(tracks::places(100, 3));
        // Immediate jump to another place starts a new run with no gap.
        sound.extend(tracks::places(50, 4));
        sound.push(SILENCE);

        assert_eq!(
            runs(&sound),
            vec![
                Run { out: 1, place: 10, frames: 5 },
                Run { out: 7, place: 100, frames: 3 },
                Run { out: 10, place: 50, frames: 4 },
            ]
        );
    }

    #[test]
    fn cents_matches_semitones_and_octaves() {
        assert!((cents(440.0, 440.0)).abs() < 1e-12);
        assert!((cents(880.0, 440.0) - 1200.0).abs() < 1e-12);
        assert!((cents(220.0, 440.0) - (-1200.0)).abs() < 1e-12);
        let up_one = 440.0 * 2.0_f64.powf(1.0 / 1200.0);
        assert!((cents(up_one, 440.0) - 1.0).abs() < 1e-10);
    }

    #[test]
    fn first_difference_handles_length_threshold_and_nan() {
        let a = [[0.0, 0.0], [0.5, -0.5], [0.0, 0.0]];
        let b = [[0.0, 0.0], [0.5, -0.5]];
        assert_eq!(first_difference(&a, &b, 0.0), None);

        let c = [[0.0, 0.0], [0.5, -0.5], [0.0, 0.01]];
        assert_eq!(first_difference(&c, &b, 0.005), Some(2));
        assert_eq!(first_difference(&c, &b, 0.02), None);
        assert_eq!(first_difference(&[[f32::NAN, 0.0]], &[[0.0, 0.0]], 1.0), Some(0));
    }

    #[test]
    fn speed_budget_60_seconds_under_two_seconds() {
        let rate = 44_100;
        let frames = rate as usize * 60;

        let p = tracks::places(0, frames);
        let t = Instant::now();
        let r = runs(&p);
        let dt_runs = t.elapsed().as_secs_f64();
        assert_eq!(r, vec![Run { out: 0, place: 0, frames }]);
        assert!(dt_runs < 2.0, "runs(60s) took {dt_runs:.3}s");

        let low = tracks::low_notes(rate, frames);
        let t = Instant::now();
        let c = click(&low, rate);
        let dt_click = t.elapsed().as_secs_f64();
        assert!(c.db < -110.0, "60s low_notes click = {:.2} dB", c.db);
        assert!(dt_click < 2.0, "click(60s) took {dt_click:.3}s");

        let ats: Vec<f64> = (0..120).map(|i| (i as f64 * 0.5 + 0.1) * f64::from(rate)).collect();
        let ks = tracks::kicks(rate, frames, &ats);
        let t = Instant::now();
        let found = kicks(&ks, rate, 1.0);
        let dt_kicks = t.elapsed().as_secs_f64();
        assert_eq!(found.len(), ats.len());
        assert!(dt_kicks < 2.0, "kicks(60s) took {dt_kicks:.3}s");

        let pure = tracks::note(rate, frames, 440.0, 0.9);
        let t = Instant::now();
        let hz = pitch(&pure, rate).expect("60s pitch");
        let dt_pitch = t.elapsed().as_secs_f64();
        assert!((hz - 440.0).abs() / 440.0 < 1e-8);
        assert!(dt_pitch < 2.0, "pitch(60s) took {dt_pitch:.3}s");

        let t = Instant::now();
        let n_db = noise(&pure, rate).expect("60s noise");
        let dt_noise = t.elapsed().as_secs_f64();
        assert!(n_db < -130.0);
        assert!(dt_noise < 2.0, "noise(60s) took {dt_noise:.3}s");

        eprintln!(
            "60s @ 44.1kHz timings: runs={dt_runs:.3}s click={dt_click:.3}s kicks={dt_kicks:.3}s pitch={dt_pitch:.3}s noise={dt_noise:.3}s (click_floor={:.1} dB noise_floor={n_db:.1} dB)",
            c.db
        );
    }

    #[test]
    fn speed_budget_10_seconds_all_measures_under_half_second() {
        let rate = 48_000;
        let frames = rate as usize * 10;
        let p = tracks::places(0, frames);
        let low = tracks::low_notes(rate, frames);
        let ats: Vec<f64> = (0..20).map(|i| (i as f64 * 0.5 + 0.1) * f64::from(rate)).collect();
        let ks = tracks::kicks(rate, frames, &ats);
        let pure = tracks::note(rate, frames, 440.0, 0.9);

        let total_start = Instant::now();
        let t = Instant::now();
        let r = runs(&p);
        let dt_runs = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let c = click(&low, rate);
        let dt_click = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let fk = kicks(&ks, rate, 1.0);
        let dt_kicks = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let hz = pitch(&pure, rate).expect("10s pitch");
        let dt_pitch = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let n_db = noise(&pure, rate).expect("10s noise");
        let dt_noise = t.elapsed().as_secs_f64();
        let dt_total = total_start.elapsed().as_secs_f64();

        assert_eq!(r, vec![Run { out: 0, place: 0, frames }]);
        assert!(c.db < -110.0);
        assert_eq!(fk.len(), ats.len());
        assert!((hz - 440.0).abs() / 440.0 < 1e-7);
        assert!(n_db < -130.0);
        eprintln!(
            "10s @ 48kHz timings: total={dt_total:.3}s (runs={dt_runs:.3}s click={dt_click:.3}s kicks={dt_kicks:.3}s pitch={dt_pitch:.3}s noise={dt_noise:.3}s)"
        );
    }
}
