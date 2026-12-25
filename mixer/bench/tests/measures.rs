//! Checks the measures themselves. Each one gets a sound whose answer is known, and each one gets a mixer with a fault that
//! was put in on purpose, and must notice it.

use mixer_bench::measure::curve::{answer, curve, point, quarter_turn, spread};
use mixer_bench::measure::fourier::octave;
use mixer_bench::measure::hands::{Case, change, long_note};
use mixer_bench::measure::ideal::{self, Scale};
use mixer_bench::measure::{Bent, click, correlation, db, echo, frames, from_db, limiter, noise, reverb};
use mixer_bench::report::{self, Row, Target};
use mixer_bench::signals;
use mixer_core::{Channel, Control, Frame, Mixer, Move};
use std::f64::consts::TAU;

use Control::*;

const A: Channel = Channel::A;
const RATE: u32 = 48_000;

/// Noise that dies away by 60 dB in `seconds`: a perfect reverb.
fn dying(seconds: f64, length: f64, rate: u32) -> Vec<Frame> {
    // The numbers of a room spread like the sum of many others, and the density is counted against that.
    let mut random = signals::Random::new(21);
    let mut one = || (0..12).map(|_| random.signed()).sum::<f32>() / 6.0;
    let sound: Vec<Frame> = (0..frames(length, rate)).map(|_| [one(), one()]).collect();
    let volume = |i: usize| from_db(-60.0 * i as f64 / f64::from(rate) / seconds) as f32;
    sound.iter().enumerate().map(|(i, x)| x.map(|n| n * volume(i))).collect()
}

fn failed(rows: &[Row], what: &str) -> bool {
    let rows: Vec<_> = rows.iter().filter(|r| r.what.starts_with(what)).collect();
    assert!(!rows.is_empty(), "no row {what}");
    rows.iter().any(|r| !r.passed())
}

/// A mixer whose output goes through `change`, one number at a time. The first argument is the side.
fn spoiled(rate: u32, mut change: impl FnMut(usize, usize, f32) -> f32 + 'static) -> Bent<Mixer> {
    Bent::sound(Mixer::new(rate), move |start, _, room, _| {
        for (i, x) in room.iter_mut().enumerate() {
            *x = [change(0, start + i, x[0]), change(1, start + i, x[1])];
        }
    })
}

/// The room, some frames later than it should be.
fn later(rate: u32, by: usize) -> Bent<Mixer> {
    let mut memory = vec![vec![0.0; by]; 2];
    spoiled(rate, move |side, i, x| std::mem::replace(&mut memory[side][i % by], x))
}

/// Everything 0.2 dB louder than asked, from a gain knob that stands a little to the right.
fn turned(control: Control, by: f32) -> impl Fn(u32) -> Bent<Mixer> {
    move |rate| {
        Bent::hand(Mixer::new(rate), move |m| Move {
            value: if m.control == control { m.value + by } else { m.value },
            ..m
        })
    }
}

/// A mixer in which one control doesn't start where the spec says.
fn already(control: Control, value: f32) -> impl Fn(u32) -> Mixer {
    move |rate| {
        let mut mix = Mixer::new(rate);
        mix.turn(Move { control, value, at: 0 }).expect("the queue is empty");
        mix
    }
}

#[test]
fn the_perfect_moving_filter_has_the_curve_of_the_spec_when_it_stands() {
    for (place, lift) in [(-1.0, 3.0), (-0.5, 12.0), (0.4, 3.0), (1.0, -3.0)] {
        let n = 96_000;
        let one = (0..n).map(|i| if i == 0 { 1.0 } else { 0.0 });
        let sound = ideal::moving_filter(one, std::iter::repeat_n(place, n), lift, RATE);
        for hz in [50.0, 100.0, 1_000.0, 5_000.0] {
            let wanted = db(ideal::filter(ideal::edge(place), lift, place < 0.0, hz, Scale::Bent(RATE)));
            let there = point(&sound, hz, RATE).db();
            assert!((there - wanted).abs() < 0.01, "{place}, {hz} Hz: {there}, not {wanted}");
        }
    }
}

#[test]
fn the_curve_of_a_known_filter() {
    // One pole at 1 kHz: -3 dB and an eighth of a turn there.
    let (rate, hz) = (192_000, 1_000.0);
    let part = 1.0 - (-TAU * hz / f64::from(rate)).exp();
    let mut memory = 0.0;
    let sound: Vec<f64> = (0..20_000)
        .map(|i| {
            memory += part * (if i == 0 { 1.0 } else { 0.0 } - memory);
            memory
        })
        .collect();
    let there = point(&sound, hz, rate);
    assert!((there.db() + 3.01).abs() < 0.05 && (there.angle + TAU / 8.0).abs() < 0.03, "{there:?}");
    // A pure delay has a volume of 1 everywhere.
    let late: Vec<f64> = (0..100).map(|i| if i == 7 { 1.0 } else { 0.0 }).collect();
    assert!((point(&late, 12_345.0, rate).volume - 1.0).abs() < 1e-12);
    // The quarter turn of a filter of order 2 is its edge: the band filter has no turn in its middle, so it isn't found there.
    let band = octave(&late[7..], 1_000.0, rate);
    assert_eq!(quarter_turn(&band, 900.0, 1_100.0, rate), None);
}

#[test]
fn the_curve_finds_a_wrong_knob() {
    let hz = spread(20.0, 20_000.0, 60);
    let worst = |mix: &mut Bent<Mixer>| {
        let points = curve(mix, &[(Low(A), 1.0)], &hz, 0.2);
        let away =
            |p: &mixer_bench::measure::curve::Point| (p.db() - db(ideal::bass(from_db(6.0), p.hz, Scale::Plain))).abs();
        points.iter().map(away).fold(0.0, f64::max)
    };
    assert!(worst(&mut turned(Low(A), 0.0)(RATE)) < 0.5);
    assert!(worst(&mut turned(Low(A), -0.12)(RATE)) > 0.5);
}

#[test]
fn the_edge_of_the_filter_finds_a_wrong_knob() {
    assert!(!failed(&report::filter(turned(Filter(A), 0.0)), "Filter, edge"));
    assert!(failed(&report::filter(turned(Filter(A), 0.01)), "Filter, edge"));
    assert!(failed(&report::filter(already(Resonance, 0.45)), "Filter, lift"));
}

#[test]
fn the_volumes_find_wrong_knobs_and_a_late_hand() {
    let good = report::volumes(Mixer::new);
    assert!(good.iter().all(Row::passed), "{:?}", good.iter().find(|r| !r.passed()));
    assert!(failed(&report::volumes(turned(Gain(A), 0.03)), "Gain"));
    assert!(failed(&report::volumes(turned(Blend, 0.02)), "Blend"));
    assert!(failed(&report::volumes(turned(Main, -0.02)), "Main volume"));
    let late = |rate| Bent::hand(Mixer::new(rate), |m| Move { at: if m.at > 0 { m.at + 64 } else { 0 }, ..m });
    assert!(failed(&report::volumes(late), "Follows the hand"));
    // One single bit.
    let bit = |rate| spoiled(rate, |_, i, x| if i == 9_999 { f32::from_bits(x.to_bits() ^ 1) } else { x });
    assert!(failed(&report::volumes(bit), "Unchanged in the middle"));
}

#[test]
fn the_noise_of_a_note() {
    let note = long_note(1_000.0, 1.0, RATE, 48_000);
    let with = |level: f64| -> Vec<Frame> {
        let add = |i: usize| (level * (TAU * 3_000.0 * i as f64 / f64::from(RATE)).sin()) as f32;
        note.iter().enumerate().skip(24_000).map(|(i, x)| x.map(|n| n + add(i))).collect()
    };
    for wanted in [-60.0, -100.0, -120.0] {
        let there = noise(&with(from_db(wanted)), RATE).expect("a note");
        assert!((there - wanted).abs() < 0.5, "{there}, not {wanted}");
    }
    assert!(failed(&report::distortion(|r| spoiled(r, |_, _, x| x + 1e-5 * x * x * x)), "Noise"));
}

#[test]
fn a_click_is_as_loud_as_it_is_at_every_rate() {
    // A note that jumps by a hundredth of full volume. Above 3 kHz a jump keeps about its own size.
    let step = |rate: u32| {
        let sound: Vec<Frame> = long_note(50.0, 0.5, rate, rate as usize)
            .iter()
            .enumerate()
            .map(|(i, x)| x.map(|n| if i > rate as usize / 2 { n + 0.01 } else { n }))
            .collect();
        click(&sound[rate as usize / 4..], rate)
    };
    let levels = [44_100, 48_000, 96_000, 192_000].map(|r| step(r).db);
    // The engine's measure was made for rates up to 96 kHz. It holds at 192 too.
    assert!(levels.iter().all(|l| (l - levels[1]).abs() < 1.0 && (-50.0..-40.0).contains(l)), "{levels:?}");
    let still = click(&long_note(400.0, 1.0, RATE, 48_000)[12_000..], RATE).db;
    assert!(still < -110.0, "a note alone: {still}");
}

#[test]
fn the_table_of_clicks_finds_a_step() {
    let case = Case::new("slider", Slider(A), 0.0, 1.0, &[]);
    let good = change(|| Mixer::new(RATE), &case, 100.0, 0.05, None).worst_db();
    // The control starts to move 0.25 s after the start.
    let bad = change(|| spoiled(RATE, |_, i, x| if i > 13_000 { x + 0.0005 } else { x }), &case, 100.0, 0.05, None);
    assert!(good < -80.0 && bad.worst_db() > -70.0, "{good} and {}", bad.worst_db());
}

#[test]
fn echoes_that_come_late_or_too_loud_are_found() {
    assert!(report::echoes(Mixer::new).iter().all(Row::passed));
    assert!(failed(&report::echoes(|r| later(r, 1)), "Echo, when"));
    assert!(failed(&report::echoes(|r| spoiled(r, |_, _, x| x * 1.02)), "Echo, the first one"));
    let ghost = |r| spoiled(r, |_, i, x| if i == 200_000 { x + 1e-9 } else { x });
    assert!(failed(&report::echoes(ghost), "Echo, when it has died"));
}

#[test]
fn a_time_that_glides_is_found() {
    let sound = signals::noise(31, 0.5, 40_000);
    // From 1000 frames to 800 within 200 ms, like a tape that changes its speed.
    let gap = |i: usize| 1_000 - (i.saturating_sub(10_000) / 48).min(200);
    let glided: Vec<Frame> = (0..sound.len()).map(|i| i.checked_sub(gap(i)).map_or([0.0; 2], |k| sound[k])).collect();
    let late = echo::how_late(&sound, &glided, 700..1_100, 40);
    assert!(late.iter().any(|l| (850..950).contains(&l.gap) && l.like > 0.6), "times in between are seen");
    assert!(late.iter().filter(|l| l.at < 9_900).all(|l| l.gap == 1_000));
}

#[test]
fn a_perfect_reverb_passes_and_a_bad_one_does_not() {
    for (seconds, rate) in [(0.4, 48_000), (1.8, 48_000), (1.8, 192_000)] {
        let sound = dying(seconds, seconds * 1.5, rate);
        let side = reverb::side(&sound, 0);
        for hz in [500.0, 1_000.0, 8_000.0] {
            let t = reverb::time_to_60(&side, hz, rate, -5.0, -65.0);
            assert!((t / seconds - 1.0).abs() < 0.08, "{seconds} s at {hz} Hz: {t}");
        }
        let (mean, _) = reverb::density_between(&side, 0.08, seconds, rate);
        assert!((mean - 1.0).abs() < 0.05, "noise has a density of 1: {mean}");
        assert!(correlation(&sound).abs() < 0.1);
        let late = reverb::evened(&side, 0.08, seconds, seconds, rate);
        let (note, _) = reverb::loudest_note(&late, 300.0, 8_000.0, rate);
        assert!(note < 0.0, "no note sticks out of noise: {note}");
        // One note, as loud as all the notes of 1000 Hz around it.
        let with: Vec<f64> = late
            .iter()
            .enumerate()
            .map(|(i, x)| x + 0.3 * (TAU * 1_000.0 * i as f64 / f64::from(rate)).sin())
            .collect();
        let (note, hz) = reverb::loudest_note(&with, 300.0, 8_000.0, rate);
        assert!(note > 0.0 && (hz - 1_000.0).abs() < 20.0, "{note} at {hz}");
        // Only one number in fifty.
        let thin: Vec<f64> = side.iter().enumerate().map(|(i, x)| if i % 50 == 0 { *x } else { 0.0 }).collect();
        assert!(reverb::density(&thin, 0.2, rate) < 0.3);
    }
    let same: Vec<Frame> = dying(1.0, 1.0, RATE).iter().map(|x| [x[0]; 2]).collect();
    assert!((correlation(&same) - 1.0).abs() < 1e-9);
    assert!(reverb::returns_db(&[1.0, 0.0, 0.0, 0.0], 1_000.0, 20_000.0, RATE).abs() < 1e-9);
}

#[test]
fn faults_in_the_reverb_are_found() {
    let good = report::room(Mixer::new);
    assert!(good.iter().all(Row::passed), "{:?}", good.iter().find(|r| !r.passed()));
    assert!(failed(&report::room(turned(ReverbLength, 0.05)), "Reverb, length"));
    let mono = |r| Bent::sound(Mixer::new(r), |_, _, room, _| room.iter_mut().for_each(|x| x[1] = x[0]));
    assert!(failed(&report::room(mono), "Reverb, left and right"));
    assert!(failed(&report::room(|r| spoiled(r, |_, _, x| 1.5 * x)), "Reverb, steady noise"));
    assert!(failed(&report::room(|r| later(r, 48)), "Reverb, start"));
}

#[test]
fn the_wave_between_the_numbers() {
    // A quarter of the rate, with every number at 0.707 of the wave.
    let wave: Vec<f64> = (0..2_000).map(|i| (TAU * (0.25 * f64::from(i) + 0.125)).sin()).collect();
    let peak = limiter::true_peak(&wave[..]);
    assert!((peak - 1.0).abs() < 0.02, "{peak}");
}

#[test]
fn faults_in_the_limiter_are_found() {
    let good = report::limits(Mixer::new);
    assert!(good.iter().all(Row::passed), "{:?}", good.iter().find(|r| !r.passed()));
    assert!(failed(&report::limits(|r| spoiled(r, |_, _, x| x * 1.000_01)), "Limiter, never above"));
    assert!(failed(&report::limits(|r| spoiled(r, |_, _, x| x - 0.01 * x * x * x)), "Limiter, distortion"));
    assert!(failed(&report::limits(|r| later(r, 48)), "Limiter, looks ahead"));
}

#[test]
fn faults_in_the_lights_are_found() {
    assert!(report::lights(Mixer::new).iter().all(Row::passed));
    // The light follows a gain that is half a dB too high.
    assert!(failed(&report::lights(already(Gain(A), 0.08)), "Light of a channel"));
}

#[test]
fn a_slow_block_and_too_much_memory_are_found() {
    let slow = |rate| {
        Bent::sound(Mixer::new(rate), |start, _, _, _| {
            if start == 64 * 500 {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        })
    };
    // A block of 64 frames lasts 1.33 ms, so one of them takes at least 75% of it in every run. The mean hardly changes.
    let runs: Vec<Vec<f64>> = (0..3).map(|_| report::times(slow, RATE, 64, 1.0)).collect();
    let slowest = report::slowest_in_every_run(&runs);
    assert!(slowest > 70.0 && report::mean(&runs[0]) < slowest / 2.0, "{slowest}");
    // A block that is slow only once belongs to another program.
    assert_eq!(report::slowest_in_every_run(&[vec![2.0, 9.0, 2.0], vec![2.0, 2.0, 8.0]]), 2.0);
    let (mix, bytes) = deck_bench::guard::peak(|| (Mixer::new(192_000), vec![0_u8; 25_000_000]));
    assert!(bytes > 25_000_000 && mix.0.rate() == 192_000);
}

#[test]
fn a_row_without_a_number_never_passes() {
    for target in [Target::Most(1.0), Target::Least(1.0), Target::Near(1.0, 1.0)] {
        let row = Row { what: "x", on: String::new(), measured: f64::NAN, unit: "", target };
        assert!(!row.passed(), "{target:?}");
    }
}

#[test]
fn the_curves_for_the_page_are_complete() {
    let text = report::curves_json(Mixer::new);
    assert_eq!(text.matches("\"low\"").count(), 15);
    assert_eq!(text.matches("\"place\"").count(), 9);
    for list in text.split("\"db\":[").skip(1).chain(text.split("\"hz\":[").skip(1)) {
        let numbers =
            list.split(']').next().unwrap_or_default().split(',').filter(|x| x.parse::<f64>().is_ok()).count();
        assert_eq!(numbers, 200);
    }
    let flat = answer(&mut Mixer::new(RATE), &[], 0.01);
    assert_eq!(flat[0], 1.0);
}
