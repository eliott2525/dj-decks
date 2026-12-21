//! The rules of the test tracks. If one of them breaks, every measurement on that track means nothing.

mod sounds;

use deck_bench::tracks::{kicks, low_notes, note, place, places};
use deck_core::{CHUNK, Frame, MAX_FRAMES, SILENCE, Track};
use sounds::{RATES, Random, above_3k, db, ms, only};
use std::f64::consts::TAU;

/// How many of these frames give a place. They are all wrong, so each place is a wrong answer.
fn wrong_answers(count: usize, mut frame: impl FnMut() -> Frame) -> usize {
    (0..count).filter(|_| place(frame()).is_some()).count()
}

const MANY: usize = 300_000;
/// One in ten thousand.
const ALLOWED: usize = MANY / 10_000;

fn loudest(sound: &[Frame]) -> f64 {
    sound.iter().flatten().fold(0.0, |m, n| f64::max(m, f64::from(n.abs())))
}

/// The place of a random frame, anywhere in the longest track.
fn anywhere(random: &mut Random) -> (u64, Frame) {
    let at = random.below(MAX_FRAMES);
    (at, places(at, 1)[0])
}

#[test]
fn every_frame_of_places_says_its_own_place() {
    for first in [0, 1, CHUNK as u64 - 5, 65_530, 1 << 23, (1 << 24) - 5, 158_760_000, MAX_FRAMES - 100_000] {
        let track = places(first, 100_000);
        assert_eq!(track.len(), 100_000);
        for (i, frame) in track.iter().enumerate() {
            assert_eq!(place(*frame), Some(first + i as u64));
        }
    }
}

#[test]
fn places_are_right_anywhere_up_to_the_longest_track() {
    let mut random = Random(1);
    for _ in 0..MANY {
        let (at, frame) = anywhere(&mut random);
        assert_eq!(place(frame), Some(at));
    }
}

#[test]
fn a_piece_of_places_is_the_same_as_in_the_whole() {
    let whole = places(0, 10_000);
    assert_eq!(places(1234, 500), whole[1234..1734]);
    assert!(places(7, 0).is_empty());
}

#[test]
fn places_survive_in_a_track_bit_for_bit() {
    let track = Track::from_frames(44_100, &places(0, 40_000));
    let mut out = vec![SILENCE; 40_000];
    track.read(0, &mut out);
    assert!(out.iter().enumerate().all(|(i, f)| place(*f) == Some(i as u64)));
}

#[test]
fn silence_and_bad_numbers_have_no_place() {
    for bad in [0.0, -0.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, f32::MIN, 1e-40, 2.0, 8.0] {
        assert_eq!(place([bad, bad]), None, "{bad}");
        for (_, frame) in [anywhere(&mut Random(2)), anywhere(&mut Random(3))] {
            assert_eq!(place([frame[0], bad]), None, "{bad} on the right");
            assert_eq!(place([bad, frame[1]]), None, "{bad} on the left");
        }
    }
}

#[test]
fn left_and_right_swapped_have_no_place() {
    let mut random = Random(4);
    let wrong = wrong_answers(MANY, || {
        let [left, right] = anywhere(&mut random).1;
        [right, left]
    });
    assert!(wrong <= ALLOWED, "{wrong} wrong answers");
}

#[test]
fn one_side_on_both_speakers_has_no_place() {
    for side in 0..2 {
        let mut random = Random(5);
        let wrong = wrong_answers(MANY, || [anywhere(&mut random).1[side]; 2]);
        assert!(wrong <= ALLOWED, "{wrong} wrong answers for side {side}");
    }
}

#[test]
fn a_frame_made_quieter_or_turned_over_has_no_place() {
    // Halves and quarters matter most: they change no digit of the number, only its size.
    for gain in [0.999_999_9, 0.999, 0.9, 0.7, 0.5, 0.25, 0.125, 0.001, -1.0, -0.5] {
        let mut random = Random(6);
        let wrong = wrong_answers(MANY, || anywhere(&mut random).1.map(|n| n * gain));
        assert!(wrong <= ALLOWED, "{wrong} wrong answers at {gain}");
    }
}

#[test]
fn a_blend_of_two_places_has_no_place() {
    for near in [true, false] {
        for weight in [0.001, 0.25, 0.5, 0.9, 0.999] {
            let mut random = Random(7);
            let wrong = wrong_answers(MANY, || {
                let at = random.below(MAX_FRAMES - 1);
                // Two neighbours are what a deck that reads between two frames blends.
                let other = if near { at + 1 } else { random.below(MAX_FRAMES) };
                let (a, b) = (places(at, 1)[0], places(other, 1)[0]);
                let blend = [0, 1].map(|side| a[side] * weight + b[side] * (1.0 - weight));
                // Rounding can give back one of the two exactly. Then the answer isn't wrong.
                if blend == a || blend == b { SILENCE } else { blend }
            });
            assert!(wrong <= ALLOWED, "{wrong} wrong answers at {weight}, neighbours: {near}");
        }
    }
}

#[test]
fn left_of_one_place_with_right_of_another_has_no_place() {
    for away in [1, 2, 64, 256, 441, 1 << 15, 1 << 16, 1 << 20] {
        let mut random = Random(8);
        let wrong = wrong_answers(MANY, || {
            let at = random.below(MAX_FRAMES - away);
            let (a, b) = (places(at, 1)[0], places(at + away, 1)[0]);
            // Two places may share one side. Then the frame is really one of them, and the answer isn't wrong.
            if a[0] == b[0] || a[1] == b[1] { SILENCE } else { [a[0], b[1]] }
        });
        assert!(wrong <= ALLOWED, "{wrong} wrong answers for sides {away} frames apart");
    }
}

#[test]
fn the_smallest_change_of_one_number_has_no_place() {
    for side in 0..2 {
        let mut random = Random(9);
        let wrong = wrong_answers(MANY, || {
            let mut frame = anywhere(&mut random).1;
            frame[side] = frame[side].next_up();
            frame
        });
        assert!(wrong <= ALLOWED, "{wrong} wrong answers for side {side}");
    }
}

#[test]
fn music_has_no_place() {
    let mut random = Random(10);
    let wrong = wrong_answers(MANY, || [random.number() as f32, random.number() as f32]);
    assert!(wrong <= ALLOWED, "{wrong} wrong answers in hiss");
    let sound = sounds::low(44_100, MANY);
    let mut frames = sound.iter().copied();
    let wrong = wrong_answers(MANY, || frames.next().unwrap());
    assert!(wrong <= ALLOWED, "{wrong} wrong answers in low notes");
}

#[test]
fn no_track_is_louder_than_full_volume_and_all_are_the_same_each_time() {
    for rate in RATES {
        let second = rate as usize;
        let at = [0.0, 20_000.5];
        let make = || {
            [places(0, second), low_notes(rate, 5 * second), kicks(rate, second, &at), note(rate, second, 440.0, 1.0)]
        };
        for (i, (track, again)) in make().iter().zip(make()).enumerate() {
            assert!(loudest(track) <= 1.0, "track {i} at {rate} Hz peaks at {}", loudest(track));
            assert!(*track == again, "track {i} at {rate} Hz changes");
        }
    }
}

#[test]
fn left_and_right_differ_in_every_track() {
    let tracks =
        [places(0, 44_100), low_notes(44_100, 44_100), kicks(44_100, 8000, &[0.0]), note(44_100, 44_100, 440.0, 0.5)];
    for (i, track) in tracks.iter().enumerate() {
        let most = loudest(track);
        let apart = track.iter().fold(0.0, |m, f| f64::max(m, f64::from((f[0] - f[1]).abs())));
        assert!(apart > most / 100.0, "the sides of track {i} differ by {apart} at most");
    }
}

#[test]
fn low_notes_are_as_long_as_asked_and_near_full_volume() {
    for rate in RATES {
        for frames in [0, 1, 1000] {
            assert_eq!(low_notes(rate, frames).len(), frames);
        }
        let track = low_notes(rate, 5 * rate as usize);
        assert!(loudest(&track) > 0.7, "the peak is {}", loudest(&track));
        for side in 0..2 {
            assert!(loudest(&only(side, &track)) > 0.35, "side {side} is quiet");
        }
    }
}

#[test]
fn low_notes_have_nothing_above_3_khz() {
    for rate in RATES {
        let found = above_3k(&low_notes(rate, rate as usize), rate);
        assert!(found < -120.0, "{found} dB above 3 kHz at {rate} Hz");
    }
}

#[test]
fn low_notes_never_start_or_stop() {
    let rate = 44_100;
    let track = low_notes(rate, 10 * rate as usize);
    for side in 0..2 {
        let levels: Vec<f64> = track
            .chunks(2 * rate as usize)
            .map(|c| (c.iter().map(|f| f64::from(f[side]).powi(2)).sum::<f64>() / c.len() as f64).sqrt())
            .collect();
        for level in &levels {
            assert!((db(*level) - db(levels[0])).abs() < 1.0, "the level moves: {levels:?}");
        }
    }
}

/// How loud each whole frequency from `from` to `to` is, in dB, over the 2 seconds of `sound`.
fn spectrum(sound: &[Frame], rate: u32, side: usize, from: u32, to: u32) -> Vec<f64> {
    let len = sound.len() as f64;
    let window = |i: usize| {
        let turn = TAU * i as f64 / len;
        0.358_75 - 0.488_29 * turn.cos() + 0.141_28 * (2.0 * turn).cos() - 0.011_68 * (3.0 * turn).cos()
    };
    let ready: Vec<f64> = sound.iter().enumerate().map(|(i, f)| f64::from(f[side]) * window(i)).collect();
    (from..=to)
        .map(|hz| {
            let (sin, cos) = (TAU * f64::from(hz) / f64::from(rate)).sin_cos();
            let (mut x, mut y, mut re, mut im) = (1.0, 0.0, 0.0, 0.0);
            for n in &ready {
                re += n * x;
                im += n * y;
                (x, y) = (x * cos - y * sin, x * sin + y * cos);
            }
            db(re.hypot(im) * 2.0 / (len * 0.358_75))
        })
        .collect()
}

#[test]
fn low_notes_are_several_notes_all_below_200_hz() {
    let rate = 44_100;
    let track = low_notes(rate, 2 * rate as usize);
    for side in 0..2 {
        let low = spectrum(&track, rate, side, 5, 199);
        let notes = low.windows(3).filter(|w| w[1] > -40.0 && w[1] >= w[0] && w[1] > w[2]).count();
        assert!(notes >= 2, "{notes} notes on side {side}");
        // The window spreads a note over 4 Hz, so a note just below 200 Hz is still seen until 204 Hz.
        let high = spectrum(&track, rate, side, 204, 1000).into_iter().fold(f64::NEG_INFINITY, f64::max);
        assert!(high < -80.0, "a note at {high} dB above 200 Hz on side {side}");
    }
}

#[test]
fn kicks_are_silent_before_and_long_after() {
    for rate in RATES {
        let start = ms(rate, 50.0);
        let track = kicks(rate, rate as usize, &[start as f64]);
        assert_eq!(track.len(), rate as usize);
        assert!(track[..start].iter().all(|f| *f == SILENCE));
        assert!(loudest(&track[start + ms(rate, 300.0)..]) < 0.001, "a kick lasts more than 300 ms");
        assert!(loudest(&track[start + ms(rate, 100.0)..]) > 0.001, "a kick lasts less than 100 ms");
    }
}

#[test]
fn a_kick_starts_sharply() {
    for rate in RATES {
        let track = kicks(rate, rate as usize, &[1000.0]);
        let start = loudest(&track[1000..1000 + ms(rate, 5.0)]);
        assert!(start > loudest(&track) / 4.0, "after 5 ms, only {start} of {}", loudest(&track));
        assert!(loudest(&track) > 0.25, "the kick is quiet: {}", loudest(&track));
    }
}

#[test]
fn the_same_kick_comes_every_time() {
    let length = 14_000;
    for part in [0.0, 0.25, 0.5, 0.9] {
        let at = [500.0 + part, 20_500.0 + part, 60_500.0 + part];
        let track = kicks(44_100, 80_000, &at);
        for start in [20_500, 60_500] {
            for i in 0..length {
                for side in 0..2 {
                    let apart = (track[500 + i][side] - track[start + i][side]).abs();
                    assert!(apart < 1e-6, "frame {i} of a kick moved by {part} differs by {apart}");
                }
            }
        }
    }
}

#[test]
fn a_kick_can_start_between_two_frames() {
    let early = kicks(44_100, 20_000, &[1000.0]);
    let between = kicks(44_100, 20_000, &[1000.5]);
    let late = kicks(44_100, 20_000, &[1001.0]);
    assert!(early != between && between != late);
    assert_eq!(between[1000], SILENCE, "nothing comes before the start");
    // Halfway, the sum of the two whole neighbours is twice the kick in the middle, except at its sharp start.
    for i in 1100..5000 {
        let halfway = f64::midpoint(f64::from(early[i][0]), f64::from(late[i][0]));
        assert!((f64::from(between[i][0]) - halfway).abs() < 0.01, "frame {i}");
    }
}

#[test]
fn kicks_at_the_ends_of_the_track_are_cut_and_never_panic() {
    assert!(kicks(44_100, 1000, &[]).iter().all(|f| *f == SILENCE));
    assert!(kicks(44_100, 0, &[0.0]).is_empty());
    assert!(loudest(&kicks(44_100, 1000, &[0.0])) > 0.0);
    let cut = kicks(44_100, 1000, &[900.0]);
    assert_eq!(cut.len(), 1000);
    assert_eq!(cut[900..], kicks(44_100, 1000, &[0.0])[..100]);
    assert!(kicks(44_100, 1000, &[1000.0, 5000.0]).iter().all(|f| *f == SILENCE));
}

#[test]
fn a_note_is_the_formula_with_right_a_quarter_turn_behind() {
    for rate in RATES {
        for (hz, level) in [(20.0, 1.0), (440.0, 0.5), (440.0, 0.001), (15_000.0, 1.0)] {
            let track = note(rate, 10_000, hz, level);
            assert_eq!(track.len(), 10_000);
            let (sin, cos) = (TAU * hz / f64::from(rate)).sin_cos();
            // Where the note starts in its turn is free. After that, each frame follows from the one before it.
            for pair in track.windows(2) {
                let [left, right] = pair[0].map(f64::from);
                let next = [left * cos - right * sin, right * cos + left * sin];
                for (found, next) in pair[1].iter().zip(next) {
                    let apart = (f64::from(*found) - next).abs();
                    assert!(apart < level * 1e-6, "{hz} Hz at {rate} Hz is off by {apart}");
                }
                assert!((left.hypot(right) - level).abs() < level * 1e-6, "the level of the note is wrong");
            }
        }
    }
}

#[test]
fn a_long_note_does_not_drift() {
    let rate = 48_000;
    let track = note(rate, 60 * rate as usize, 440.0, 1.0);
    // 440 Hz fits a whole number of times in one second.
    let last = 59 * rate as usize;
    for i in 0..1000 {
        assert!((track[i][0] - track[last + i][0]).abs() < 1e-5);
    }
}
