//! The rules W1 to W6 of `../../SPEC.md`, on sounds whose answer is known.

use deck_core::{Frame, Track};
use decks_wave::{Column, Damaged, Wave, draw};
use std::f64::consts::TAU;

const RATES: [u32; 3] = [44_100, 48_000, 96_000];

fn sound(rate: u32, seconds: f64, at: impl Fn(f64) -> f64) -> Wave {
    let frames = (seconds * f64::from(rate)) as usize;
    let frames: Vec<Frame> = (0..frames).map(|n| [at(n as f64 / f64::from(rate)) as f32; 2]).collect();
    draw(&Track::from_frames(rate, &frames))
}

/// A kick drum that starts at 0: a low note that falls from 150 to 50 Hz.
fn kick(t: f64) -> f64 {
    if t < 0.0 { 0.0 } else { (TAU * (50.0 * t + 100.0 * 0.03 * (1.0 - (-t / 0.03).exp()))).sin() * (-t / 0.15).exp() }
}

#[test]
fn each_frame_is_in_exactly_one_column() {
    for rate in [8_000, 11_025, 22_050, 44_100, 48_000, 88_200, 96_000, 192_000, 100, 7] {
        for frames in [0_u64, 1, 2, 146, 147, 293, 294, 295, 319, 320, 321, 20_000] {
            let count = (frames * 150).div_ceil(u64::from(rate)) as usize;
            let wave = draw(&Track::from_frames(rate, &vec![[0.0; 2]; frames as usize]));
            assert_eq!((wave.columns.len(), wave.frames, wave.rate), (count, frames, rate));
        }
        // One loud number, and nothing else. Exactly one column has it.
        for place in [0_usize, 1, 73, 74, 293, 294, 319, 320, 639, 640, 16_383, 16_384, 19_999] {
            for side in 0..2 {
                let mut frames = vec![[0.0; 2]; 20_000];
                frames[place][side] = -1.0;
                let peaks: Vec<u8> = draw(&Track::from_frames(rate, &frames)).columns.iter().map(|c| c.peak).collect();
                let full: Vec<usize> = (0..peaks.len()).filter(|&n| peaks[n] > 0).collect();
                // The only column whose frames hold this place.
                let right = (0..peaks.len()).find(|n| (n + 1) * rate as usize / 150 > place).unwrap();
                assert_eq!((full, peaks[right]), (vec![right], 255), "frame {place} at {rate} Hz");
            }
        }
    }
}

#[test]
fn a_pure_note_is_loud_in_its_own_band_only() {
    for rate in RATES {
        for (band, notes) in
            [[40.0, 63.0, 100.0], [500.0, 632.0, 800.0], [4_500.0, 6_300.0, 12_000.0]].iter().enumerate()
        {
            for note in notes {
                let wave = sound(rate, 1.0, |t| 0.8 * (TAU * note * t).sin());
                let loudest = wave.columns[30..120].iter().map(|c| [c.low, c.mid, c.high][band]).max().unwrap();
                assert!((190..=206).contains(&loudest), "{note} Hz at {rate}: {loudest}");
                for column in &wave.columns[30..120] {
                    let bands = [column.low, column.mid, column.high];
                    for (other, &loud) in bands.iter().enumerate().filter(|(other, _)| *other != band) {
                        assert!(bands[band] >= 4 * loud, "{note} Hz at {rate}: {bands:?}, {other}");
                    }
                }
            }
        }
    }
}

/// Rule W4: a lone kick that starts in column `n` starts in column `n - 1`, `n` or `n + 1` of `peak` and of `low`.
#[test]
fn a_lone_kick_starts_in_its_column_of_peak_and_low() {
    for rate in RATES {
        for step in 0..60 {
            let start = 0.5 + f64::from(step) * 0.00037;
            let wave = sound(rate, 1.0, |t| 0.9 * kick(t - start));
            for (name, of) in [("peak", (|c| c.peak) as fn(&Column) -> u8), ("low", |c| c.low)] {
                let first = wave.columns.iter().position(|c| of(c) > 12).unwrap() as i64;
                assert!((first - (start * 150.0) as i64).abs() <= 1, "{name}, a kick at {start} s, {rate} Hz");
            }
        }
    }
}

/// Rule W4: under a loud bass, a kick still starts within one column in `peak`. So this is where a screen compares the
/// beat line.
///
/// One can see it as long as the kick is more than twice as loud as the bass. From there on the two can cancel each
/// other: a kick of 0.55 on a bass of 0.3 stays as quiet as the bass for up to 12 ms, in 12 of 360 cases that we
/// calculated. That is in the sound itself. The drawing changes in the right column with any bass.
#[test]
fn a_kick_under_a_loud_bass_starts_in_its_column_of_peak() {
    for rate in RATES {
        for note in [41.2, 55.0, 73.4, 98.0, 110.0] {
            for loud in [0.1, 0.2, 0.26, 0.3, 0.4] {
                let bass = |t: f64| loud * (TAU * note * t).sin();
                let alone = sound(rate, 0.5, bass);
                let loudest = alone.columns.iter().map(|c| c.peak).max().unwrap();
                // The kick meets the bass in each of its phases, and starts at each place in a column.
                for step in 0..40 {
                    let start = 0.3 + f64::from(step) * 0.00137;
                    let n = (start * 150.0) as i64;
                    let wave = sound(rate, 0.5, |t| bass(t) + 0.55 * kick(t - start));
                    let what = format!("a kick at {start} s, a bass of {note} Hz and {loud}, {rate} Hz");
                    let changed = wave.columns.iter().zip(&alone.columns).position(|(a, b)| a.peak != b.peak);
                    assert!((changed.unwrap() as i64 - n).abs() <= 1, "{what}: changed in {changed:?}");
                    if loud < 0.55 / 2.0 {
                        let seen = wave.columns.iter().position(|c| c.peak > loudest);
                        assert!((seen.unwrap() as i64 - n).abs() <= 1, "{what}: seen in {seen:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn the_ends_and_the_blocks_leave_no_trace() {
    // The filters work in blocks. A steady note must look the same everywhere, also where two blocks meet.
    let wave = sound(44_100, 3.0, |t| 0.5 * (TAU * 75.0 * t).sin());
    assert!(wave.columns[30..420].iter().all(|c| c.low.abs_diff(wave.columns[60].low) <= 1 && c.high == 0));
    for rate in RATES {
        assert!(sound(rate, 2.0, |_| 0.0).columns.iter().all(|c| *c == Column::default()));
        let loud = sound(rate, 0.5, |t| if (t * 100.0) as i64 % 2 == 0 { 8.0 } else { -8.0 });
        assert!(loud.columns.iter().all(|c| c.peak == 255 && c.low == 255));
        // Opposite sides don't cancel each other.
        let wide: Vec<Frame> =
            (0..rate).map(|n| (TAU * 60.0 * f64::from(n) / f64::from(rate)).sin() as f32).map(|x| [x, -x]).collect();
        assert!(draw(&Track::from_frames(rate, &wide)).columns[20..100].iter().all(|c| c.low > 150));
    }
    assert_eq!(draw(&Track::from_frames(44_100, &[[0.2, -0.5]])).columns[0].peak, 128);
}

#[test]
fn the_overview_keeps_the_loudest() {
    let mut wave = sound(44_100, 10.0, |_| 0.0);
    assert_eq!(wave.columns.len(), 1500);
    for place in (0..1500).step_by(7) {
        wave.columns[place].low = 200;
        for width in [1, 2, 7, 400, 1000, 1499, 1500, 5000] {
            let small = wave.overview(width);
            assert_eq!(small.len(), width.min(1500));
            assert_eq!(small.iter().filter(|c| c.low == 200).count(), 1);
        }
        wave.columns[place].low = 0;
    }
    // With a different number in each group, the widths can be counted.
    for width in [1, 3, 400, 1499] {
        let edges: Vec<usize> = (0..=width).map(|n| n * 1500 / width).collect();
        let widths: Vec<usize> = edges.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(widths.iter().max().unwrap() - widths.iter().min().unwrap() <= 1);
    }
    assert!(wave.overview(0).is_empty());
    assert!(draw(&Track::from_frames(44_100, &[])).overview(100).is_empty());
}

#[test]
fn the_bytes_come_back_and_damage_is_noticed() {
    let wave = sound(48_000, 0.3, |t| 0.7 * kick(t));
    let bytes = wave.to_bytes();
    assert_eq!(bytes.len(), 4 * wave.columns.len() + 36);
    assert_eq!(Wave::from_bytes(&bytes), Ok(wave));
    let odd = Wave { rate: 0, frames: u64::MAX, columns: vec![] };
    assert_eq!(Wave::from_bytes(&odd.to_bytes()), Ok(odd));
    for place in 0..bytes.len() {
        for flip in [1, 0x80, 0xff] {
            let mut wrong = bytes.clone();
            wrong[place] ^= flip;
            assert_eq!(Wave::from_bytes(&wrong), Err(Damaged));
        }
        let mut wrong = bytes.clone();
        wrong.remove(place);
        assert_eq!(Wave::from_bytes(&wrong), Err(Damaged));
        wrong.insert(place, bytes[place]);
        wrong.insert(place, 0);
        assert_eq!(Wave::from_bytes(&wrong), Err(Damaged));
        assert_eq!(Wave::from_bytes(&bytes[..place]), Err(Damaged));
        assert_eq!(Wave::from_bytes(&bytes[place + 1..]), Err(Damaged));
    }
}
