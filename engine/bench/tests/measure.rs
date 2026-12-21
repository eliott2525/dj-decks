//! Is each measurement right? The sounds come from our own formulas first, and from `tracks` after that.

mod sounds;

use deck_bench::measure::{Click, Kick, Run, cents, click, first_difference, kicks, noise, pitch, runs};
use deck_bench::tracks::{self, places};
use deck_core::{Frame, MAX_FRAMES, SILENCE};
use sounds::{
    CLICK, LATE, NOISE, PITCH, RATES, above_3k, db, hiss, level, low, mix, ms, only, panic_of, sound, step, tone,
    whistle,
};
use std::f64::consts::TAU;

// Runs.

fn run(out: usize, place: u64, frames: usize) -> Run {
    Run { out, place, frames }
}

#[test]
fn a_track_played_from_start_to_end_is_one_run() {
    assert_eq!(runs(&places(0, 50_000)), [run(0, 0, 50_000)]);
    assert_eq!(runs(&places(123_456, 1000)), [run(0, 123_456, 1000)]);
    assert_eq!(runs(&places(MAX_FRAMES - 10, 10)), [run(0, MAX_FRAMES - 10, 10)]);
}

#[test]
fn silence_and_an_empty_sound_have_no_run() {
    assert_eq!(runs(&[]), []);
    assert_eq!(runs(&[SILENCE; 1000]), []);
}

#[test]
fn silence_before_between_and_after_belongs_to_no_run() {
    let sound = [vec![SILENCE; 7], places(100, 50), vec![SILENCE; 1], places(150, 60), vec![SILENCE; 9]].concat();
    assert_eq!(runs(&sound), [run(7, 100, 50), run(58, 150, 60)]);
}

#[test]
fn a_jump_ends_a_run_and_starts_another() {
    for (from, to) in [(0, 5000), (5000, 0), (5000, 5001), (5000, 4999), (5000, 5000)] {
        let sound = [places(from, 100), places(to, 100)].concat();
        let wanted = [run(0, from, 100), run(100, to, 100)];
        assert_eq!(runs(&sound), wanted, "from {from} to {to}");
    }
}

#[test]
fn a_lost_frame_and_a_repeated_frame_are_seen() {
    let track = places(0, 1000);
    let lost = [&track[..500], &track[501..]].concat();
    assert_eq!(runs(&lost), [run(0, 0, 500), run(500, 501, 499)]);
    let repeated = [&track[..500], &track[499..]].concat();
    assert_eq!(runs(&repeated), [run(0, 0, 500), run(500, 499, 501)]);
}

#[test]
fn a_track_read_backwards_or_twice_as_fast_has_no_run_longer_than_a_frame() {
    let track = places(1000, 200);
    let backwards: Vec<Frame> = track.iter().rev().copied().collect();
    let fast: Vec<Frame> = track.iter().step_by(2).copied().collect();
    assert_eq!(runs(&backwards), (0..200).map(|i| run(i, 1199 - i as u64, 1)).collect::<Vec<_>>());
    assert_eq!(runs(&fast), (0..100).map(|i| run(i, 1000 + 2 * i as u64, 1)).collect::<Vec<_>>());
}

#[test]
fn a_blend_belongs_to_no_run() {
    let (old, new) = (places(1000, 2000), places(90_000, 2000));
    let sound: Vec<Frame> = (0..2000)
        .map(|i| match i {
            0..800 => old[i],
            800..1241 => {
                let weight = (i - 799) as f32 / 442.0;
                [0, 1].map(|side| old[i][side] * (1.0 - weight) + new[i][side] * weight)
            }
            _ => new[i],
        })
        .collect();
    // One blended frame in ten thousand may look like a place, so very short runs don't count here.
    let long: Vec<Run> = runs(&sound).into_iter().filter(|r| r.frames > 2).collect();
    assert_eq!(long, [run(0, 1000, 800), run(1241, 91_241, 759)]);
}

#[test]
fn a_track_that_was_changed_is_no_run() {
    let track = places(5000, 1000);
    type Change = fn(Frame) -> Frame;
    let changes: [(&str, Change); 4] = [
        ("swapped", |[l, r]| [r, l]),
        ("quieter", |f| f.map(|n| n / 2.0)),
        ("only left", |[l, _]| [l, 0.0]),
        ("turned over", |f| f.map(|n| -n)),
    ];
    for (name, change) in changes {
        let sound: Vec<Frame> = track.iter().map(|f| change(*f)).collect();
        assert!(runs(&sound).iter().all(|r| r.frames <= 2), "{name}");
    }
}

#[test]
fn one_side_that_lags_by_one_frame_is_seen() {
    let track = places(5000, 1001);
    let sound: Vec<Frame> = track.windows(2).map(|w| [w[1][0], w[0][1]]).collect();
    // One side may be the same in many neighbours, so shorter runs are possible. One whole run isn't.
    assert!(runs(&sound).iter().all(|r| r.frames < 1000));
}

// Clicks.

#[track_caller]
fn assert_near(found: f64, wanted: f64, apart: f64) {
    assert!((found - wanted).abs() <= apart, "{found} instead of {wanted}, give or take {apart}");
}

#[track_caller]
fn assert_click_at(found: Click, at: usize, rate: u32) {
    assert!(found.frame.abs_diff(at) <= ms(rate, 1.0), "found at {} instead of {at}, at {rate} Hz", found.frame);
}

/// Half a second of low music.
fn music(rate: u32) -> Vec<Frame> {
    low(rate, rate as usize / 2)
}

#[test]
fn our_own_music_is_clean_by_our_own_filter() {
    for rate in RATES {
        assert!(above_3k(&music(rate), rate) < -125.0);
        // The whistle has the level we say it has.
        let whistle = whistle(rate, 4000, 2000, 6000.0, level(-75.0));
        assert_near(above_3k(&whistle, rate), -75.0, 0.5);
    }
}

#[test]
fn music_without_a_click_is_far_below_the_target() {
    for rate in RATES {
        let own = click(&music(rate), rate).db;
        assert!(own < CLICK - 20.0, "{own} dB at {rate} Hz");
        let track = click(&tracks::low_notes(rate, rate as usize / 2), rate).db;
        assert!(track < CLICK - 20.0, "{track} dB at {rate} Hz");
    }
}

#[test]
fn a_click_at_minus_75_is_caught_and_one_at_minus_85_passes() {
    for rate in RATES {
        let music = music(rate);
        let at = 10_007;
        for hz in [4000.0, 6000.0, 10_000.0, 15_000.0] {
            for wanted in [-75.0, -85.0] {
                let sound = mix(&music, &whistle(rate, music.len(), at, hz, level(wanted)));
                let found = click(&sound, rate);
                assert_near(found.db, wanted, 1.5);
                assert_eq!(found.db > CLICK, wanted > CLICK);
                assert_click_at(found, at, rate);
            }
        }
    }
}

#[test]
fn a_loud_click_has_its_real_level() {
    let rate = 44_100;
    for wanted in [-60.0, -40.0, -20.0, 0.0] {
        let sound = whistle(rate, 20_000, 9000, 6000.0, level(wanted));
        assert_near(click(&sound, rate).db, wanted, 1.5);
    }
}

#[test]
fn a_steady_high_note_counts_too() {
    for rate in RATES {
        let music = music(rate);
        for wanted in [-75.0, -85.0] {
            let sound = mix(&music, &tone(rate, music.len(), 5000.0, level(wanted)));
            assert_near(click(&sound, rate).db, wanted, 1.5);
        }
    }
}

#[test]
fn a_jump_is_found_where_it_is_wherever_it_is() {
    for rate in RATES {
        let music = music(rate);
        // The edges of blocks, one frame on each side of them, and places inside.
        for at in [255, 256, 257, 4095, 4096, 4097, 8192, 16_383, 16_384, 16_385, 12_345] {
            let found = click(&mix(&music, &step(music.len(), at, 0.05)), rate);
            assert!(found.db > CLICK + 20.0, "{} dB at {rate} Hz, frame {at}", found.db);
            assert_click_at(found, at, rate);
        }
    }
}

#[test]
fn a_jump_next_to_an_end_of_the_sound_is_found() {
    for rate in RATES {
        let music = music(rate);
        for from_end in [1, 2, 5, 20, 100, ms(rate, 5.0)] {
            for at in [from_end, music.len() - from_end] {
                let found = click(&mix(&music, &step(music.len(), at, 0.5)), rate);
                assert!(found.db > CLICK, "{} dB at {rate} Hz, frame {at} of {}", found.db, music.len());
                assert_click_at(found, at, rate);
            }
        }
    }
}

#[test]
fn a_jump_ten_times_bigger_is_20_db_louder() {
    let rate = 44_100;
    let at = 9000;
    let of = |height| click(&step(20_000, at, height), rate).db;
    assert_near(of(0.1) - of(0.01), 20.0, 0.1);
    assert_near(of(0.01) - of(0.001), 20.0, 0.1);
    // What is above 3 kHz in a jump is at most half its height.
    assert!(of(0.1) < -20.0, "{} dB", of(0.1));
}

#[test]
fn the_same_click_measures_the_same_at_every_rate() {
    for hz in [4000.0, 8000.0, 15_000.0] {
        let found = RATES.map(|rate| click(&whistle(rate, ms(rate, 200.0), ms(rate, 100.0), hz, 0.01), rate).db);
        assert_near(found[1], found[0], 1.0);
        assert_near(found[2], found[0], 1.0);
    }
    let found = RATES.map(|rate| click(&step(ms(rate, 200.0), ms(rate, 100.0), 0.1), rate).db);
    assert_near(found[1], found[0], 1.5);
    assert_near(found[2], found[0], 1.5);
}

#[test]
fn one_wrong_frame_is_a_click() {
    for rate in RATES {
        for bad in [SILENCE, [1.0, 1.0]] {
            let mut sound = music(rate);
            // A moment where the music is away from zero on both sides.
            let at = (9000..).find(|i| sound[*i].iter().all(|n| n.abs() > 0.2)).unwrap();
            sound[at] = bad;
            let found = click(&sound, rate);
            assert!(found.db > CLICK + 20.0, "{} dB at {rate} Hz", found.db);
            assert_click_at(found, at, rate);
        }
    }
}

#[test]
fn a_repeated_and_a_lost_frame_of_music_are_clicks() {
    let rate = 44_100;
    let music = music(rate);
    // Left is steep here, so one frame more or less makes a jump of -46 dB.
    let steep = |i: &usize| (music[*i][0] - music[*i - 1][0]).abs() > 0.005;
    let at = (9000..).find(steep).unwrap();
    let repeated = [&music[..at], &music[at - 1..]].concat();
    let lost = [&music[..at], &music[at + 1..]].concat();
    for sound in [repeated, lost] {
        let found = click(&sound, rate);
        assert!(found.db > CLICK, "{} dB", found.db);
        assert_click_at(found, at, rate);
    }
}

#[test]
fn a_click_on_one_side_only_counts_in_full() {
    for rate in RATES {
        let music = music(rate);
        let click_on_both = whistle(rate, music.len(), 9000, 6000.0, level(-75.0));
        let both = click(&mix(&music, &click_on_both), rate).db;
        for side in 0..2 {
            let found = click(&mix(&music, &only(side, &click_on_both)), rate);
            assert_near(found.db, both, 0.5);
            assert_click_at(found, 9000, rate);
        }
    }
}

#[test]
fn clicks_that_are_opposite_on_both_sides_do_not_cancel() {
    let rate = 44_100;
    let music = music(rate);
    let mut opposite = whistle(rate, music.len(), 9000, 6000.0, level(-75.0));
    for frame in &mut opposite {
        frame[1] = -frame[1];
    }
    assert_near(click(&mix(&music, &opposite), rate).db, -75.0, 1.5);
}

#[test]
fn of_two_clicks_the_louder_one_is_reported() {
    let rate = 44_100;
    let music = music(rate);
    for (quiet, loud) in [(5000, 15_000), (15_000, 5000)] {
        for side in 0..2 {
            let first = whistle(rate, music.len(), quiet, 6000.0, level(-70.0));
            let second = only(side, &whistle(rate, music.len(), loud, 6000.0, level(-50.0)));
            let found = click(&mix(&mix(&music, &first), &second), rate);
            assert_near(found.db, -50.0, 1.5);
            assert_click_at(found, loud, rate);
        }
    }
}

#[test]
fn a_smooth_change_of_level_is_no_click() {
    for rate in RATES {
        let music = music(rate);
        let (from, length) = (8000.0, f64::from(rate) / 10.0);
        // Down to a tenth, and all the way to silence.
        for end in [0.1, 0.0] {
            let sound: Vec<Frame> = music
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let done = ((i as f64 - from) / length).clamp(0.0, 1.0);
                    let gain = end + (1.0 - end) * (0.5 + 0.5 * (TAU / 2.0 * done).cos());
                    f.map(|n| (f64::from(n) * gain) as f32)
                })
                .collect();
            let found = click(&sound, rate).db;
            assert!(found < CLICK - 10.0, "{found} dB at {rate} Hz, down to {end}");
        }
    }
}

#[test]
fn cutting_a_piece_out_of_the_music_makes_no_click() {
    for rate in RATES {
        let music = music(rate);
        for start in [1, 57, 1000, 3333, 7000, 9001] {
            let found = click(&music[start..start + 8000], rate).db;
            assert!(found < CLICK - 10.0, "{found} dB for a piece from {start} at {rate} Hz");
        }
    }
}

#[test]
fn a_very_short_piece_of_music_has_no_click() {
    for rate in RATES {
        let music = music(rate);
        for frames in [1, 2, 3, 10, 64, 127, 256, 1000, 3000] {
            for start in [0, 777, 5000] {
                let found = click(&music[start..start + frames], rate).db;
                assert!(found < CLICK, "{found} dB for {frames} frames from {start} at {rate} Hz");
            }
        }
    }
}

#[test]
fn silence_is_minus_infinity() {
    for rate in RATES {
        for frames in [0, 1, 2, 100, 20_000] {
            assert_eq!(click(&vec![SILENCE; frames], rate).db, f64::NEG_INFINITY, "{frames} frames");
        }
    }
}

#[test]
fn a_steady_level_is_no_click() {
    for frames in [1, 10, 20_000] {
        let found = click(&vec![[0.5, -0.5]; frames], 44_100).db;
        assert!(found < CLICK - 10.0, "{found} dB for {frames} frames");
    }
}

/// Our choice: a sound with a bad number in it must never look clean. A panic is fine too.
#[test]
fn a_number_that_is_not_finite_is_never_called_clean() {
    let rate = 44_100;
    for bad in [f32::NAN, f32::INFINITY] {
        for side in 0..2 {
            let mut broken = music(rate);
            broken[9000][side] = bad;
            let mut found = 0.0;
            if panic_of(|| found = click(&broken, rate).db).is_none() {
                assert!(found.is_nan() || found > CLICK, "a click of {found} dB with {bad} in the sound");
            }
            let mut note = tone(rate, rate as usize, 440.0, 0.5);
            note[9000][side] = bad;
            let mut found = None;
            if panic_of(|| found = noise(&note, rate)).is_none() {
                assert!(found.is_none_or(|n| n.is_nan() || n > NOISE), "noise of {found:?} dB with {bad} in the sound");
            }
        }
    }
}

// Kicks. How a kick sounds is decided in `tracks`, so one single kick comes from there, and we place it ourselves.

/// One kick of `tracks`, from its first frame.
fn one_kick(rate: u32) -> Vec<Frame> {
    tracks::kicks(rate, ms(rate, 300.0), &[0.0])
}

/// Puts copies of a kick at whole frames, each with its own gain.
fn place_kicks(kick: &[Frame], frames: usize, at: &[(usize, f32)]) -> Vec<Frame> {
    let mut sound = vec![SILENCE; frames];
    for (start, gain) in at {
        for (to, from) in sound.iter_mut().skip(*start).zip(kick) {
            to[0] += from[0] * gain;
            to[1] += from[1] * gain;
        }
    }
    sound
}

/// How late a kick is, in milliseconds.
fn late(kick: Kick, wanted: f64, rate: u32) -> f64 {
    (kick.at - wanted) * 1000.0 / f64::from(rate)
}

#[track_caller]
fn assert_kicks(found: &[Kick], wanted: &[f64], rate: u32, milliseconds: f64) {
    assert_eq!(found.len(), wanted.len(), "found {found:?} instead of {wanted:?} at {rate} Hz");
    for (kick, at) in found.iter().zip(wanted) {
        let late = late(*kick, *at, rate);
        assert!(late.abs() <= milliseconds, "the kick at {at} is {late} ms late at {rate} Hz");
    }
}

#[test]
fn kicks_at_whole_frames_are_found_where_we_put_them() {
    for rate in RATES {
        let second = rate as usize;
        let at = [0, 1, 4096, 9001].map(|i| second / 2 * usize::from(i != 0) + i);
        for start in at {
            let sound = place_kicks(&one_kick(rate), 2 * second, &[(start, 1.0)]);
            let found = kicks(&sound, rate, 1.0);
            assert_kicks(&found, &[start as f64], rate, 0.01);
            assert_near(found[0].db, 0.0, 0.1);
        }
    }
}

#[test]
fn kicks_between_two_frames_are_exact_too() {
    for rate in RATES {
        let half = f64::from(rate) / 2.0;
        let at = [0.0, 0.1, 0.25, 0.5, 0.75, 0.9]
            .iter()
            .enumerate()
            .map(|(i, part)| (i as f64 * half).floor() + 100.0 + part);
        let at: Vec<f64> = at.collect();
        let found = kicks(&tracks::kicks(rate, 3 * rate as usize + 100, &at), rate, 1.0);
        assert_kicks(&found, &at, rate, 0.01);
        for kick in found {
            assert_near(kick.db, 0.0, 0.1);
        }
    }
}

#[test]
fn a_kick_just_over_the_target_is_late_and_one_just_under_is_not() {
    for rate in RATES {
        let half = rate as usize / 2;
        for (milliseconds, caught) in [(0.15, true), (0.05, false), (-0.15, true), (-0.05, false)] {
            // Our own whole frames, so the delay is known without trusting `tracks`.
            let moved = (milliseconds * f64::from(rate) / 1000.0).round();
            let at = [100, half, 2 * half].map(|i| (i, 1.0));
            let mut wrong = at;
            wrong[1].0 = (half as f64 + moved) as usize;
            let found = kicks(&place_kicks(&one_kick(rate), 4 * half, &wrong), rate, 1.0);
            assert_kicks(&found, &wrong.map(|(i, _)| i as f64), rate, 0.01);
            let lates = [0, 1, 2].map(|i| late(found[i], at[i].0 as f64, rate).abs() > LATE);
            assert_eq!(lates, [false, caught, false], "{milliseconds} ms at {rate} Hz");
        }
    }
}

#[test]
fn a_missing_kick_is_not_in_the_list() {
    let rate = 44_100;
    let at = [1000, 23_050, 67_150];
    let found = kicks(&place_kicks(&one_kick(rate), 100_000, &at.map(|i| (i, 1.0))), rate, 1.0);
    assert_kicks(&found, &at.map(|i| i as f64), rate, 0.01);
}

#[test]
fn a_kick_far_too_late_is_found_where_it_is() {
    let rate = 44_100;
    for late in [20.0, 100.0, 250.0] {
        let at = [1000, 23_050 + ms(rate, late), 60_000];
        let found = kicks(&place_kicks(&one_kick(rate), 100_000, &at.map(|i| (i, 1.0))), rate, 1.0);
        assert_kicks(&found, &at.map(|i| i as f64), rate, 0.01);
    }
}

#[test]
fn a_doubled_kick_is_two_kicks() {
    for rate in RATES {
        for apart in [250.0, 100.0, 50.0, 20.0] {
            let at = [1000, 1000 + ms(rate, apart)];
            let sound = place_kicks(&one_kick(rate), rate as usize, &at.map(|i| (i, 1.0)));
            // The second one lands on the tail of the first one, so it isn't exactly the kick we know.
            assert_kicks(&kicks(&sound, rate, 1.0), &at.map(|i| i as f64), rate, 1.0);
        }
    }
}

#[test]
fn a_kick_started_again_after_a_moment_is_two_kicks() {
    // What a loop that jumps back into its own first kick does.
    for rate in RATES {
        let kick = one_kick(rate);
        let cut = ms(rate, 50.0);
        let sound = [vec![SILENCE; 1000], kick[..cut].to_vec(), kick, vec![SILENCE; 1000]].concat();
        assert_kicks(&kicks(&sound, rate, 1.0), &[1000.0, (1000 + cut) as f64], rate, 1.0);
    }
}

#[test]
fn the_level_of_a_kick_is_measured() {
    let rate = 48_000;
    for gain in [2.0, 1.1, 0.9, 0.5, 0.1] {
        let sound = place_kicks(&one_kick(rate), 40_000, &[(5000, gain)]);
        let found = kicks(&sound, rate, 1.0);
        assert_kicks(&found, &[5000.0], rate, 0.01);
        assert_near(found[0].db, db(f64::from(gain)), 0.1);
    }
}

#[test]
fn a_quiet_kick_between_loud_ones_is_found() {
    let rate = 44_100;
    let sound = place_kicks(&one_kick(rate), 80_000, &[(1000, 1.0), (24_000, 0.1), (47_000, 1.0)]);
    let found = kicks(&sound, rate, 1.0);
    assert_kicks(&found, &[1000.0, 24_000.0, 47_000.0], rate, 0.01);
    assert_near(found[1].db, -20.0, 0.5);
}

#[test]
fn two_kicks_at_the_same_moment_are_one_kick_twice_as_loud() {
    let rate = 44_100;
    let found = kicks(&place_kicks(&one_kick(rate), 40_000, &[(5000, 1.0), (5000, 1.0)]), rate, 1.0);
    assert_kicks(&found, &[5000.0], rate, 0.01);
    assert_near(found[0].db, db(2.0), 0.1);
}

#[test]
fn a_little_hiss_makes_no_kick_and_moves_none() {
    for rate in RATES {
        let at = [1000, rate as usize / 2];
        let clean = place_kicks(&one_kick(rate), rate as usize, &at.map(|i| (i, 1.0)));
        let found = kicks(&mix(&clean, &hiss(clean.len(), level(-80.0), 1)), rate, 1.0);
        assert_kicks(&found, &at.map(|i| i as f64), rate, 0.02);
    }
}

#[test]
fn silence_and_very_short_sounds_have_no_kick() {
    for rate in RATES {
        for frames in [0, 1, 2, 10, 64, 40_000] {
            assert_eq!(kicks(&vec![SILENCE; frames], rate, 1.0), []);
        }
    }
}

#[test]
fn a_kick_played_at_another_speed_is_found_when_the_speed_is_given() {
    // A track made at 50 kHz and played at 48 kHz is slower by exactly 48/50. All of these are exact.
    for (made, played) in [(50_000, 48_000), (40_000, 48_000), (42_000, 44_100), (49_000, 44_100), (52_500, 44_100)] {
        let speed = f64::from(played) / f64::from(made);
        let at = [500.0, 30_000.0, 60_000.25];
        let found = kicks(&tracks::kicks(made, 90_000, &at), played, speed);
        assert_kicks(&found, &at, played, 0.02);
        for kick in found {
            assert_near(kick.db, 0.0, 0.2);
        }
    }
}

// Pitch.

#[test]
fn a_note_is_exact_to_one_part_in_a_million_over_5_seconds() {
    for rate in RATES {
        for hz in [20.0, 55.3, 440.0, 1000.0, 9999.9, 20_000.0] {
            let found = pitch(&tone(rate, 5 * rate as usize, hz, 0.5), rate).expect("a clear note");
            assert!((found / hz - 1.0).abs() < 1e-6, "{found} Hz instead of {hz} at {rate} Hz");
        }
    }
}

#[test]
fn a_note_of_half_a_second_is_enough() {
    for rate in RATES {
        for hz in [20.0, 55.3, 440.0, 1000.0, 20_000.0] {
            let found = pitch(&tone(rate, rate as usize / 2, hz, 0.5), rate).expect("a clear note");
            assert_near(1200.0 * (found / hz).log2(), 0.0, PITCH / 4.0);
        }
    }
}

#[test]
fn a_note_just_over_1_cent_away_is_caught_and_one_just_under_passes() {
    let rate = 48_000;
    for wanted in [1.3, 0.7, -1.3, -0.7, 0.0] {
        let hz = 440.0 * 2.0_f64.powf(wanted / 1200.0);
        let found = cents(pitch(&tone(rate, 5 * rate as usize, hz, 0.8), rate).expect("a clear note"), 440.0);
        assert_near(found, wanted, 0.005);
        assert_eq!(found.abs() > PITCH, wanted.abs() > PITCH);
    }
}

#[test]
fn a_speed_just_over_the_target_is_caught_and_one_just_under_passes() {
    // The target is 0.001%.
    for (wrong, caught) in [(1.3e-5, true), (0.7e-5, false), (-1.3e-5, true), (-0.7e-5, false)] {
        let sound = tone(44_100, 5 * 44_100, 440.0 * (1.0 + wrong), 0.8);
        let found = pitch(&sound, 44_100).expect("a clear note") / 440.0 - 1.0;
        assert_near(found, wrong, 1e-6);
        assert_eq!(found.abs() > 1e-5, caught);
    }
}

#[test]
fn the_level_and_the_start_of_a_note_do_not_change_its_pitch() {
    let rate = 44_100;
    for level in [1.0, 0.01, 0.001] {
        let note = tone(rate, 5 * rate as usize + 50, 441.7, level);
        for start in [0, 13, 50] {
            let found = pitch(&note[start..start + 5 * rate as usize], rate).expect("a clear note");
            assert!((found / 441.7 - 1.0).abs() < 1e-6, "{found} Hz at level {level}");
        }
    }
}

#[test]
fn a_note_from_tracks_has_its_pitch() {
    for rate in RATES {
        let found = pitch(&tracks::note(rate, 5 * rate as usize, 440.0, 0.5), rate).expect("a clear note");
        assert!((found / 440.0 - 1.0).abs() < 1e-6, "{found} Hz");
    }
}

#[test]
fn a_note_that_wobbles_slowly_has_its_average_pitch_and_is_not_clean() {
    let rate = 44_100;
    // 10 whole wobbles of 0.1 cent in 5 seconds.
    let turns = 440.0 * (2.0_f64.powf(0.1 / 1200.0) - 1.0) / 2.0;
    let wobbling = sound(rate, 5 * rate as usize, |t| {
        let phase = TAU * 440.0 * t + turns * (TAU * 2.0 * t).cos();
        [0.5 * phase.sin(), -0.5 * phase.cos()]
    });
    let found = pitch(&wobbling, rate).expect("a clear note");
    assert_near(cents(found, 440.0), 0.0, 0.02);
    // The pitch looks perfect. Only the noise says that the note moves.
    assert_near(noise(&wobbling, rate).expect("a clear note"), db(turns / 2.0_f64.sqrt()), 1.0);
}

#[test]
fn a_sound_without_a_clear_note_has_no_pitch_and_no_noise() {
    let rate = 44_100;
    let second = rate as usize;
    let cases = [
        ("nothing", vec![]),
        ("one frame", vec![[0.5, 0.5]]),
        ("silence", vec![SILENCE; second]),
        ("a steady level", vec![[0.5, 0.5]; second]),
        ("hiss", hiss(second, 0.2, 3)),
        ("other hiss", hiss(5 * second, 0.01, 4)),
    ];
    for (name, sound) in cases {
        assert_eq!(pitch(&sound, rate), None, "{name}");
        assert_eq!(noise(&sound, rate), None, "{name}");
    }
}

#[test]
fn very_short_sounds_never_panic() {
    for rate in RATES {
        for frames in [2, 3, 10, 64, 127, 512, 2000] {
            let note = tone(rate, frames, 440.0, 0.5);
            let _ = pitch(&note, rate);
            let _ = noise(&note, rate);
            let _ = kicks(&one_kick(rate)[..frames], rate, 1.0);
        }
    }
}

#[test]
fn cents_follow_the_formula() {
    assert_near(cents(440.0, 440.0), 0.0, 1e-12);
    assert_near(cents(880.0, 440.0), 1200.0, 1e-9);
    assert_near(cents(440.0, 880.0), -1200.0, 1e-9);
    assert_near(cents(440.0 * 1.04, 440.0), 67.900_234, 1e-5);
    assert_near(cents(440.0 * 2.0_f64.powf(1.3 / 1200.0), 440.0), 1.3, 1e-9);
}

// Noise.

/// Two seconds of 440 Hz at half volume.
fn clean_note(rate: u32) -> Vec<Frame> {
    tone(rate, 2 * rate as usize, 440.0, 0.5)
}

#[test]
fn a_pure_note_is_far_below_the_target() {
    for rate in RATES {
        for hz in [20.0, 440.0, 441.234, 15_000.0] {
            for level in [1.0, 0.01] {
                let found = noise(&tone(rate, 2 * rate as usize, hz, level), rate).expect("a clear note");
                assert!(found < NOISE - 20.0, "{found} dB for {hz} Hz at {rate} Hz and level {level}");
            }
        }
        let found = noise(&tracks::note(rate, rate as usize / 2, 440.0, 0.5), rate).expect("a clear note");
        assert!(found < NOISE - 10.0, "{found} dB for half a second at {rate} Hz");
    }
}

#[test]
fn a_false_note_just_over_the_target_is_caught_and_one_just_under_passes() {
    for rate in RATES {
        let clean = clean_note(rate);
        for hz in [50.0, 437.0, 450.0, 880.0, 15_000.0] {
            for wanted in [-85.0, -95.0] {
                let sound = mix(&clean, &tone(rate, clean.len(), hz, 0.5 * level(wanted)));
                let found = noise(&sound, rate).expect("a clear note");
                assert_near(found, wanted, 1.0);
                assert_eq!(found > NOISE, wanted > NOISE);
            }
        }
    }
}

#[test]
fn hiss_just_over_the_target_is_caught_and_hiss_just_under_passes() {
    for rate in RATES {
        let clean = clean_note(rate);
        for wanted in [-85.0, -95.0] {
            // The average level of a note is its peak over the square root of 2.
            let hiss = hiss(clean.len(), 0.5 / 2.0_f64.sqrt() * level(wanted), 5);
            let found = noise(&mix(&clean, &hiss), rate).expect("a clear note");
            assert_near(found, wanted, 1.0);
            assert_eq!(found > NOISE, wanted > NOISE);
        }
    }
}

#[test]
fn noise_is_against_the_level_of_the_note() {
    let rate = 44_100;
    for loud in [1.0, 0.1, 0.01] {
        let note = tone(rate, 2 * rate as usize, 440.0, loud);
        let sound = mix(&note, &tone(rate, note.len(), 1000.0, loud * level(-60.0)));
        assert_near(noise(&sound, rate).expect("a clear note"), -60.0, 1.0);
    }
}

#[test]
fn noise_on_one_side_only_is_caught() {
    let rate = 44_100;
    let clean = clean_note(rate);
    for side in 0..2 {
        let sound = mix(&clean, &only(side, &tone(rate, clean.len(), 1000.0, 0.5 * level(-80.0))));
        let found = noise(&sound, rate).expect("a clear note");
        // 3 dB less when both sides are averaged.
        assert!((-84.0..=-79.0).contains(&found), "{found} dB for side {side}");
    }
}

#[test]
fn a_level_that_wobbles_is_noise() {
    let rate = 44_100;
    let sound = sound(rate, 5 * rate as usize, |t| {
        let gain = 0.5 * (1.0 + 0.001 * (TAU * 2.0 * t).sin());
        [gain * (TAU * 440.0 * t).sin(), -gain * (TAU * 440.0 * t).cos()]
    });
    assert_near(noise(&sound, rate).expect("a clear note"), db(0.001 / 2.0_f64.sqrt()), 1.0);
}

#[test]
fn a_drop_out_is_noise_wherever_it_is() {
    for rate in RATES {
        let clean = clean_note(rate);
        let length = ms(rate, 5.0);
        for start in [0, 100, clean.len() / 2, clean.len() - length] {
            let mut sound = clean.clone();
            sound[start..start + length].fill(SILENCE);
            let found = noise(&sound, rate).expect("a clear note");
            // 5 ms of 2 seconds is 1 part in 400.
            assert_near(found, -26.0, 3.0);
        }
    }
}

#[test]
fn one_lost_frame_is_noise() {
    let rate = 44_100;
    let mut sound = clean_note(rate);
    sound.remove(sound.len() / 2);
    let found = noise(&sound, rate).expect("a clear note");
    // The second half is ahead of the first one, by 440/44100 of a turn.
    assert!(found > -40.0, "{found} dB");
}

#[test]
fn a_different_note_on_each_side_is_not_clean() {
    let rate = 44_100;
    let (left, right) = (clean_note(rate), tone(rate, 2 * rate as usize, 441.0, 0.5));
    let found = noise(&mix(&only(0, &left), &only(1, &right)), rate);
    assert!(found.is_none_or(|n| n > -20.0), "{found:?} dB");
}

// The first difference.

#[test]
fn the_same_recordings_have_no_difference() {
    let sound = low(44_100, 1000);
    assert_eq!(first_difference(&sound, &sound, 0.0), None);
    assert_eq!(first_difference(&[], &[], 0.0), None);
}

#[test]
fn the_first_difference_is_found_on_either_side() {
    let sound = low(44_100, 1000);
    for side in 0..2 {
        for at in [0, 1, 500, 999] {
            let mut other = sound.clone();
            other[at][side] += 0.25;
            other[999][1 - side] += 0.25;
            assert_eq!(first_difference(&sound, &other, 0.1), Some(at));
            assert_eq!(first_difference(&other, &sound, 0.1), Some(at));
        }
    }
}

#[test]
fn a_difference_must_be_more_than_the_threshold() {
    let (a, b) = ([[0.5, 0.0]], [[0.25, 0.0]]);
    assert_eq!(first_difference(&a, &b, 0.25), None);
    assert_eq!(first_difference(&a, &b, 0.25_f32.next_down()), Some(0));
    assert_eq!(first_difference(&[[0.5, 0.5]], &[[0.5, 0.5_f32.next_up()]], 0.0), Some(0));
}

#[test]
fn the_shorter_recording_is_silent_after_its_end() {
    let long = [[0.5, -0.5]; 10];
    assert_eq!(first_difference(&long, &long[..6], 0.1), Some(6));
    assert_eq!(first_difference(&long[..6], &long, 0.1), Some(6));
    assert_eq!(first_difference(&[], &long, 0.1), Some(0));
    assert_eq!(first_difference(&long, &long[..6], 0.5), None);
    let quiet_end = [&long[..], &[SILENCE; 5]].concat();
    assert_eq!(first_difference(&quiet_end, &long, 0.0), None);
}

/// Our choice: a bad number against a good one is a difference, even though no comparison with it is ever true.
#[test]
fn a_number_that_is_not_a_number_is_a_difference() {
    let good = [[0.5, 0.5]; 3];
    for side in 0..2 {
        let mut bad = good;
        bad[1][side] = f32::NAN;
        assert_eq!(first_difference(&good, &bad, 0.1), Some(1));
        assert_eq!(first_difference(&bad, &good, 0.1), Some(1));
    }
}
