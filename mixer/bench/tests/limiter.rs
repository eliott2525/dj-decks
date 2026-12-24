//! The limiter against rules 70 to 75 of `mixer/SPEC.md`.

use mixer_bench::measure::hands::long_note;
use mixer_bench::measure::limiter::{held, overtone, true_peak};
use mixer_bench::measure::{both_through, db, frames, noise, open, open_with, peak, through};
use mixer_bench::signals;
use mixer_core::{CEILING, Channel, Control, Frame, Mixer};

use Control::*;

const A: Channel = Channel::A;
const B: Channel = Channel::B;
const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];

#[test]
fn nothing_is_ever_above_the_ceiling() {
    for rate in RATES {
        let n = rate as usize / 2;
        let mut sounds: Vec<Vec<Frame>> = [20.0, 50.0, 333.0, 1_000.0, 4_321.0, 11_025.0, 19_000.0]
            .iter()
            .flat_map(|&hz| [1.8, 4.0, 7.94].map(|level| signals::note(hz, level, rate, n)))
            .collect();
        sounds.extend([2.0, 7.9].map(|level| signals::noise(3, level, n)));
        // Impulses closer to each other than the limiter looks, with other levels.
        let mut random = signals::Random::new(4);
        let mut impulses = signals::silence(n);
        for _ in 0..400 {
            impulses[random.below(n)] = [random.signed() * 8.0, random.signed() * 8.0];
        }
        sounds.push(impulses);
        for (i, s) in sounds.iter().enumerate() {
            for more in [vec![], vec![(Gain(A), 1.0), (Low(A), 1.0), (Mid(A), 1.0), (Slider(B), 1.0), (Cue(B), 1.0)]] {
                let out = both_through(&mut Mixer::new(rate), &open_with(&more), [s, s]);
                for side in [&out.room, &out.phones] {
                    let top = peak(side) / 2.0;
                    assert!(top <= f64::from(CEILING), "{rate}, sound {i}: {top}");
                }
            }
        }
    }
    assert!(f64::from(CEILING) <= 0.891, "the ceiling is -1 dB");
}

#[test]
fn below_the_ceiling_no_bit_changes() {
    for rate in RATES {
        let start = frames(0.05, rate);
        let mut sound = signals::silence(start);
        // The mixer halves it, so this just touches the ceiling.
        sound.extend(signals::noise(5, 2.0 * CEILING, rate as usize));
        let out = through(&mut Mixer::new(rate), &open(), &sound).room;
        assert!(out[start..] == sound[start..], "{rate}");
    }
}

#[test]
fn it_looks_ahead_and_turns_down_smoothly() {
    for rate in RATES {
        let place = frames(0.1, rate);
        let mut loud = vec![0.0; frames(0.3, rate)];
        loud[place] = 7.0;
        let h = held(&mut Mixer::new(rate), &[], &loud);
        let ahead = frames(0.0015, rate);
        let steady = frames(0.05, rate);
        assert!(h.volume[steady..place - ahead - 1].iter().all(|v| *v == 1.0), "{rate}: too early");
        assert!(h.volume[place - ahead + 8] < 1.0, "{rate}: too late");
        let low = 2.0 * f64::from(CEILING) / 7.0;
        assert!(h.volume[place] <= low + 1e-6 && h.volume[place] > low - 0.01, "{rate}: {}", h.volume[place]);
        let way = &h.volume[place - ahead - 1..=place];
        assert!(way.windows(2).all(|w| w[1] <= w[0] + 1e-6), "{rate}: it only goes down");
        // A straight line needs 1 / ahead for each frame. A smooth curve is steeper in its middle, and has no jump.
        let steepest = way.windows(2).map(|w| w[0] - w[1]).fold(0.0, f64::max);
        assert!(steepest < 2.5 * (1.0 - low) / ahead as f64, "{rate}: {steepest} in one frame");
        let ends = (way[0] - way[2]).max(way[way.len() - 3] - way[way.len() - 1]);
        assert!(ends < steepest, "{rate}: it starts and ends more gently than its middle");
    }
}

#[test]
fn left_and_right_get_the_same_volume() {
    let rate = 48_000;
    let loud = signals::note(80.0, 6.0, rate, 48_000);
    let quiet = signals::note(3_000.0, 0.01, rate, 48_000);
    let sound: Vec<Frame> = loud.iter().zip(&quiet).map(|(l, q)| [l[0], q[0]]).collect();
    let out = through(&mut Mixer::new(rate), &open(), &sound).room;
    for (i, (x, y)) in sound.iter().zip(&out).enumerate().skip(4_800) {
        if x[0].abs() > 0.5 && x[1].abs() > 0.001 {
            let (left, right) = (y[0] / x[0], y[1] / x[1]);
            assert!((left - right).abs() < 1e-5, "frame {i}: {left} and {right}");
        }
    }
}

#[test]
fn it_stays_down_for_30_ms_and_comes_back_in_about_150() {
    for rate in RATES {
        let place = frames(0.1, rate);
        let mut loud = vec![0.0; frames(4.0, rate)];
        loud[place] = 7.0;
        let v = held(&mut Mixer::new(rate), &[], &loud).volume;
        let low = v[place];
        let ms = |i: usize| (i as f64 - place as f64) * 1000.0 / f64::from(rate);
        let up = (place..v.len()).find(|&i| v[i] > low * 1.000_01).expect("it comes back");
        // Rule 73 asks for at least 30 ms.
        assert!((30.0..31.0).contains(&ms(up)), "{rate}: up after {} ms", ms(up));
        assert!(v[up..].windows(2).all(|w| w[1] >= w[0] - 1e-6), "{rate}: it only comes back");
        // "In about 150 ms" is read as the usual time of such a curve: 63% of the way.
        let most = (up..v.len()).find(|&i| (v[i] - low) / (1.0 - low) > 0.632).expect("it comes back");
        assert!((ms(most) - ms(up) - 150.0).abs() < 15.0, "{rate}: 63% after {} ms", ms(most) - ms(up));
        assert!(v[place + frames(2.5, rate)..].iter().all(|v| *v == 1.0), "{rate}: not exactly 1 after 2.5 s");
    }
}

#[test]
fn a_steady_loud_note_stays_clean() {
    for rate in RATES {
        for hz in [50.0, 100.0, 400.0, 1_000.0] {
            let note = long_note(hz, 4.0 * f64::from(CEILING), rate, 2 * rate as usize);
            let out = through(&mut Mixer::new(rate), &open(), &note).room;
            let bad = noise(&out[rate as usize..], rate).expect("a clear note");
            assert!(bad < -60.0, "{rate}, {hz} Hz: {bad}");
        }
    }
}

#[test]
fn after_the_loudest_sound_it_is_out_of_the_way_within_2_5_seconds() {
    let rate = 48_000;
    let end = 24_000;
    let mut sound = signals::noise(12, 8.0, end);
    sound.extend(signals::noise(13, 0.5, frames(3.0, rate)));
    let up = [(Gain(A), 1.0), (Low(A), 1.0), (Mid(A), 1.0), (High(A), 1.0)];
    let loud = through(&mut Mixer::new(rate), &open_with(&up), &sound).room;
    // The same without the loud part. The EQ adds nothing but volume here, so both must meet in every bit.
    sound[..end].fill([0.0; 2]);
    let quiet = through(&mut Mixer::new(rate), &open_with(&up), &sound).room;
    let last = loud.iter().zip(&quiet).rposition(|(a, b)| a != b).map_or(0, |i| i - end);
    println!("the last changed bit comes {last} frames after the loud part");
    assert!(last < frames(2.5, rate), "{last}");
}

/// Behind the EQ, the peaks of a steady note differ in their last digits.
#[test]
fn a_steady_loud_note_behind_the_eq_stays_clean() {
    let rate = 48_000;
    let mut worst = (f64::NEG_INFINITY, 0.0, 0.0);
    for (control, place) in [(Low(A), -1.0), (Low(A), -0.5), (High(A), -1.0), (High(A), 0.5)] {
        for hz in [50.0, 100.0, 300.0, 400.0, 440.0, 1_000.0] {
            // The knob is at its place before the note starts, or the limiter would still remember the way there.
            let mut note = signals::silence(9_600);
            note.extend(long_note(hz, 4.0 * f64::from(CEILING), rate, 96_000));
            let out = through(&mut Mixer::new(rate), &open_with(&[(control, place)]), &note).room;
            let bad = noise(&out[57_600..], rate).expect("a clear note");
            println!("{control:?} {place} {hz}: {bad:.1}");
            if bad > worst.0 {
                worst = (bad, hz, place);
            }
        }
    }
    println!("worst: {worst:?}");
    assert!(worst.0 < -60.0, "{worst:?}");
}

/// The same without the EQ: each peak is a millionth quieter than the one before. The volume may follow that and no more.
#[test]
fn a_loud_note_that_gets_quieter_very_slowly_stays_clean() {
    let rate = 48_000;
    for hz in [36.0, 50.0, 100.0, 400.0, 1_000.0] {
        let mut note = long_note(hz, 7.0, rate, 96_000);
        for (i, x) in note.iter_mut().enumerate() {
            *x = x.map(|n| (f64::from(n) * (1.0 - 1e-6 * i as f64 * hz / f64::from(rate))) as f32);
        }
        let out = through(&mut Mixer::new(rate), &open(), &note).room;
        let bad = noise(&out[48_000..], rate).expect("a clear note");
        println!("{hz} Hz: {bad:.1}");
        assert!(bad < -60.0, "{hz} Hz: {bad}");
    }
}

/// The limiter once held a peak for 15 ms only. Notes below 60 Hz with an overtone were 37 to 59 dB above their own dirt.
#[test]
fn a_loud_bass_note_with_an_overtone_stays_clean() {
    for hz in [35.0, 40.0, 50.0, 55.0, 60.0, 80.0, 110.0] {
        for (times, loud) in [(2.0, 0.4), (2.0, 1.0), (3.0, 0.4)] {
            let bad = overtone(&mut Mixer::new(48_000), hz, times, loud);
            println!("{hz} Hz and {loud} of {times} times that: {bad:.1} dB");
            assert!(bad < -60.0, "{hz} Hz and {loud} of {times} times that: {bad}");
        }
    }
}

#[test]
fn inside_there_is_room_far_above_full_volume() {
    let rate = 48_000;
    let up = [(Gain(A), 1.0), (Low(A), 1.0), (Mid(A), 1.0), (High(A), 1.0)];
    let note = long_note(1_000.0, 1.0, rate, 48_000);
    // 15 dB up, and 16 dB down again at the main volume.
    let mut places = up.to_vec();
    places.push((Main, 0.01 + 0.98 * 0.4));
    let out = through(&mut Mixer::new(rate), &open_with(&places), &note).room;
    let bad = noise(&out[24_000..], rate).expect("a clear note");
    assert!(bad < -120.0, "{bad}");
    let level = db(peak(&out[24_000..]));
    assert!((level - (15.0 - 15.92)).abs() < 0.1, "{level}");
}

#[test]
fn the_two_limiters_do_not_know_each_other() {
    let loud = signals::note(100.0, 6.0, 48_000, 24_000);
    let run =
        |main: f64, phones: f64| through(&mut Mixer::new(48_000), &open_with(&[(Main, main), (Phones, phones)]), &loud);
    let (both, room_quiet, phones_quiet) = (run(1.0, 1.0), run(0.1, 1.0), run(1.0, 0.1));
    assert!(both.phones == room_quiet.phones && both.room == phones_quiet.room);
}

/// Rule 75 says why the ceiling is at -1 dB. It is no promise, so this test only holds what was measured.
#[test]
fn the_wave_between_the_numbers_of_low_notes_stays_under_full_volume() {
    let rate = 48_000;
    for hz in [997.0, 3_001.0, 5_003.0] {
        let note = signals::note(hz, 6.0, rate, 24_000);
        let out = through(&mut Mixer::new(rate), &open(), &note).room;
        let wave = true_peak(&out.iter().map(|x| f64::from(x[0]) / 2.0).collect::<Vec<_>>());
        assert!(wave < 1.0, "{hz} Hz: {wave}");
    }
}
