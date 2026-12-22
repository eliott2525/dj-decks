//! The volume curve of every start and stop, rule 7 of `engine/SPEC.md`.

use deck_core::{START_MS, STOP_MS, frames_in, rise};
use std::f64::consts::{PI, TAU};

const RATES: [u32; 5] = [44_100, 48_000, 88_200, 96_000, 192_000];

fn lengths() -> impl Iterator<Item = (u32, usize)> {
    RATES.into_iter().flat_map(|rate| [START_MS, STOP_MS].map(|ms| (rate, frames_in(ms, rate) as usize)))
}

#[test]
fn a_time_becomes_the_nearest_number_of_frames() {
    assert_eq!((frames_in(2.0, 44_100), frames_in(2.0, 48_000), frames_in(2.0, 96_000)), (88, 96, 192));
    assert_eq!((frames_in(10.0, 44_100), frames_in(10.0, 48_000), frames_in(50.0, 44_100)), (441, 480, 2205));
    assert_eq!(frames_in(2.0, 0), 0);
}

#[test]
fn it_has_one_volume_for_each_frame_and_only_goes_up() {
    for (rate, frames) in lengths() {
        let curve = rise(frames);
        assert_eq!(curve.len(), frames, "at {rate} Hz");
        assert!(curve[0] > 0.0 && curve[0] < 1e-4 && curve[frames - 1] < 1.0 && curve[frames - 1] > 0.9999);
        assert!(curve.windows(2).all(|pair| pair[0] < pair[1]), "at {rate} Hz");
    }
}

#[test]
fn it_is_the_same_upside_down() {
    for (rate, frames) in lengths() {
        let curve = rise(frames);
        for i in 0..frames {
            let sum = curve[i] + curve[frames - 1 - i];
            assert!((sum - 1.0).abs() < 1e-6, "volumes {i} from both ends add up to {sum} at {rate} Hz");
        }
    }
}

#[test]
fn very_short_ones_work_too() {
    assert_eq!(rise(0).len(), 0);
    assert_eq!(*rise(1), [0.5]);
    let two = rise(2);
    assert!(two[0] > 0.0 && two[0] < two[1] && two[1] < 1.0);
}

/// The loudest thing above 3 kHz that a gain change adds to a steady note, in dB. The note without the change has nothing
/// there, so what is left after a sharp filter was made by the change.
fn added_above_3_khz(rate: u32, gain: impl Fn(i64) -> f64, frames: usize) -> f64 {
    // 5 ms on each side of a filter that lets nothing below 2 kHz through, and everything above 3 kHz.
    let half = i64::from(rate) / 200;
    let cut = 2500.0 / f64::from(rate);
    let low: Vec<f64> = (-half..=half)
        .map(|k| {
            let turn = PI * k as f64 / half as f64;
            let window = 0.35875 + 0.48829 * turn.cos() + 0.14128 * (2.0 * turn).cos() + 0.01168 * (3.0 * turn).cos();
            let sinc = if k == 0 { 2.0 * cut } else { (TAU * cut * k as f64).sin() / (PI * k as f64) };
            sinc * window
        })
        .collect();
    let total: f64 = low.iter().sum();
    let mut loudest = 0.0_f64;
    for hz in [40.0, 100.0, 180.0] {
        for phase in [0.0, 0.25] {
            let sound = |n: i64| gain(n) * (TAU * (hz * n as f64 / f64::from(rate) + phase)).sin();
            for n in (-half..frames as i64 + half).step_by(3) {
                let kept: f64 = (-half..=half).zip(&low).map(|(k, weight)| sound(n + k) * weight).sum();
                loudest = loudest.max((sound(n) - kept / total).abs());
            }
        }
    }
    20.0 * loudest.log10()
}

#[test]
fn it_adds_nothing_above_3_khz_louder_than_90_db_on_a_low_note() {
    for rate in [44_100, 48_000, 96_000] {
        for ms in [START_MS, STOP_MS] {
            let frames = frames_in(ms, rate) as usize;
            let curve = rise(frames);
            let volume = |n: i64| if n < 0 { 0.0 } else { curve.get(n as usize).map_or(1.0, |v| f64::from(*v)) };
            for (name, db) in [
                ("start", added_above_3_khz(rate, volume, frames)),
                ("stop", added_above_3_khz(rate, |n| 1.0 - volume(n), frames)),
            ] {
                assert!(db < -90.0, "a {name} of {ms} ms at {rate} Hz adds {db:.1} dB");
            }
        }
    }
}

#[test]
fn a_straight_line_would_fail_the_test_above() {
    let line = |n: i64| ((n + 1) as f64 / 89.0).clamp(0.0, 1.0);
    assert!(added_above_3_khz(44_100, line, 88) > -60.0);
}
