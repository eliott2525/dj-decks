//! What each control does to the volume: rules 2, 3, 5, 11, 12, 41, 44, 50, 51 and 52 of `mixer/SPEC.md`.

use mixer_bench::measure::follow::{settled, time_to, volumes};
use mixer_bench::measure::{both_through, db, frames, ideal, knob, noise, open, open_with, peak, slide, through};
use mixer_bench::{at, measure, signals};
use mixer_core::{Channel, Control, Mixer};

use Control::*;

const A: Channel = Channel::A;
const B: Channel = Channel::B;
const RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000];

fn room(places: &[(Control, f64)], channel: usize) -> f64 {
    settled(&mut Mixer::new(48_000), &open_with(places), channel).0
}

fn phones(places: &[(Control, f64)], channel: usize) -> f64 {
    settled(&mut Mixer::new(48_000), &open_with(places), channel).1
}

#[test]
fn the_middle_and_the_ends_are_exact() {
    for control in [Gain(A), Low(A), Mid(A), High(A), Filter(A)] {
        for v in [-0.02, -0.01, 0.01, 0.02] {
            assert_eq!(room(&[(control, v)], 0), 1.0, "{control:?} at {v}");
        }
    }
    assert_eq!(room(&[(Gain(A), -0.99)], 0), 0.0);
    assert_eq!(room(&[(Gain(A), 0.99)], 0), room(&[(Gain(A), 1.0)], 0));
    assert!(room(&[(Gain(A), -0.98)], 0) > 0.0);
    for control in [Slider(A), Main] {
        assert_eq!([0.0, 0.01, 0.99, 1.0].map(|v| room(&[(control, v)], 0)), [0.0, 0.0, 1.0, 1.0], "{control:?}");
    }
    assert_eq!([0.0, 0.01, 0.99, 1.0].map(|v| phones(&[(Phones, v)], 0)), [0.0, 0.0, 1.0, 1.0]);
}

/// Where a control stands at each frame after it jumped at frame 4800, from 0 to 1 or back.
fn jump(control: Control, rate: u32, up: bool) -> Vec<f64> {
    let (from, to) = if up { (0.0, 1.0) } else { (1.0, 0.0) };
    let mut moves = open_with(&[(control, from)]);
    moves.push(at(4800, control, to as f32));
    let v = volumes(&mut Mixer::new(rate), &moves, 0, 4800.0 / f64::from(rate) + 0.05);
    let v = if matches!(control, Phones | Cue(_)) { v.phones } else { v.room };
    // The volume of a slider is the square of its place. The volume of a button is its place.
    v.iter().map(|v| if control.is_switch() { *v } else { v.sqrt() }).collect()
}

#[test]
fn a_control_follows_the_hand_as_three_followers() {
    for rate in RATES {
        for control in [Main, Slider(A), Phones, Cue(A)] {
            for up in [true, false] {
                let places = jump(control, rate, up);
                let step = ideal::step_frames(rate) as f64 / f64::from(rate);
                let on = format!("{control:?} at {rate}, up {up}");
                let (half, most) = (time_to(0.5, &places, 4800, rate), time_to(0.99, &places, 4800, rate));
                // The mixer looks once per step, so it can be a step away from the curve.
                assert!((half - 0.004).abs() < step + 1e-4, "{on}: half after {half}");
                assert!((most - 0.0126).abs() < step + 1e-4, "{on}: 99% after {most}");
                for (i, p) in places[4800..].iter().enumerate() {
                    let t = i as f64 / f64::from(rate);
                    let done = if up { *p } else { 1.0 - p };
                    let (early, late) = (ideal::followed(t - step), ideal::followed(t + step));
                    assert!(done > early - 0.01 && done < late + 0.01, "{on}: {done} at {t}");
                }
                let end = 4800 + frames(0.03 + step, rate);
                let last = if up { 1.0 } else { 0.0 };
                assert!(places[end..].iter().all(|p| *p == last), "{on}: not at its place after 30 ms");
            }
        }
    }
}

#[test]
fn volumes_go_without_a_corner_and_steps_start_at_fixed_frames() {
    for rate in RATES {
        let step = ideal::step_frames(rate);
        // A move in the middle of a step counts from the next one.
        let sent = 100 * step + 3;
        let mut moves = open_with(&[(Main, 0.0)]);
        moves.push(at(sent, Main, 1.0));
        let v = volumes(&mut Mixer::new(rate), &moves, 0, 0.1).room;
        let start = sent.next_multiple_of(step);
        assert!(v[..start].iter().all(|v| *v == 0.0), "{rate}: too early");
        assert!(v[start + step] > 0.0, "{rate}: too late");
        // How much the slope changes from one frame to the next. In straight lines, all the change of a step would come in
        // one frame, 16 times as much as in a curve and more.
        let bend = |v: &[f64]| v.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f64::max);
        let places = ideal::follow((0..v.len()).map(|i| if i < start { 0.0 } else { 1.0 }), 0.0, f64::from(rate));
        let perfect = bend(&places.iter().map(|p| p * p).collect::<Vec<_>>());
        assert!(bend(&v) < 4.0 * perfect, "{rate}: a corner of {}, not {perfect}", bend(&v));
    }
}

#[test]
fn gain_is_off_to_plus_9_db() {
    assert_eq!(room(&[(Gain(A), -1.0)], 0), 0.0);
    assert_eq!(room(&[(Gain(A), 0.0)], 0), 1.0);
    for i in 1..=20 {
        let place = f64::from(i) / 20.0;
        let level = db(room(&[(Gain(A), knob(place))], 0));
        assert!((level - 9.0 * place).abs() < 0.001, "{place}: {level}");
    }
    let half = db(room(&[(Gain(A), knob(-0.5))], 0));
    assert!((half + 13.0).abs() < 0.5, "{half}");
    let way: Vec<f64> = (0..=100).map(|i| room(&[(Gain(A), knob(f64::from(i) / 100.0 - 1.0))], 0)).collect();
    assert!(way.windows(2).all(|w| w[1] > w[0]), "each part of the way is louder than the one before");
}

#[test]
fn sliders_and_volumes_are_the_square_of_the_place() {
    for i in 0..=50 {
        let place = f64::from(i) / 50.0;
        for control in [Slider(A), Main, Phones] {
            let at = [(control, slide(place))];
            let v = if control == Phones { phones(&at, 0) } else { room(&at, 0) };
            assert!((v - place * place).abs() < 1e-6, "{control:?} at {place}: {v}");
        }
    }
    assert!((db(room(&[(Slider(A), slide(0.5))], 0)) + 12.04).abs() < 0.01);
    assert!((db(room(&[(Slider(A), slide(0.1))], 0)) + 40.0).abs() < 0.01);
}

#[test]
fn the_blend_is_a_quarter_circle() {
    let mut before = (2.0, -1.0);
    for i in 0..=50 {
        let place = f64::from(i) / 50.0;
        let cued = phones(&[(Blend, slide(place)), (Slider(A), 0.0)], 0);
        let heard = phones(&[(Blend, slide(place)), (Slider(B), 1.0)], 1);
        assert!((cued.hypot(heard) - 1.0).abs() < 1e-6, "{place}: {cued} and {heard}");
        assert!(cued < before.0 && heard > before.1, "{place}: both move all the way");
        before = (cued, heard);
        match i {
            0 => assert_eq!((cued, heard), (1.0, 0.0)),
            50 => assert_eq!((cued, heard), (0.0, 1.0)),
            25 => assert!((db(cued) + 3.01).abs() < 0.01 && (db(heard) + 3.01).abs() < 0.01),
            _ => (),
        }
    }
}

#[test]
fn a_track_comes_out_at_half_and_in_every_bit() {
    for rate in RATES {
        let start = frames(0.05, rate);
        let mut sound = signals::silence(start);
        sound.extend(signals::noise(1, 1.0, 20_000));
        let mut mix = Mixer::new(rate);
        let late = mix.delay() as f64 * 1000.0 / f64::from(rate);
        assert!((late - 1.5).abs() < 0.5 * 1000.0 / f64::from(rate) + 1e-9, "{rate}: {late} ms late");
        let out = through(&mut mix, &open(), &sound);
        // It was doubled on the way here, so half of the input has become the input.
        assert!(out.room[start..] == sound[start..], "{rate}: the room");
        assert!(out.phones[start..] == sound[start..], "{rate}: the headphones");
    }
}

/// Rule 51 says that two tracks "just fit". One on top of the other they need 0 dB, and the ceiling is at -1 dB, so the
/// limiter takes 1 dB away. This test says what happens, and the words of the spec need a repair.
#[test]
fn two_tracks_on_top_of_each_other_reach_the_ceiling() {
    let note = signals::note(1000.0, 1.0, 48_000, 9600);
    let one = through(&mut Mixer::new(48_000), &open(), &note);
    assert!((peak(&one.room) / 2.0 - 0.5).abs() < 1e-6 && (peak(&one.phones) / 2.0 - 0.5).abs() < 1e-6);
    let two = both_through(&mut Mixer::new(48_000), &open_with(&[(Slider(B), 1.0), (Cue(B), 1.0)]), [&note, &note]);
    for side in [&two.room, &two.phones] {
        assert!((peak(side) / 2.0 - f64::from(mixer_core::CEILING)).abs() < 1e-6);
    }
}

#[test]
fn no_place_of_a_knob_adds_noise_or_distortion() {
    let places: [&[(Control, f64)]; 9] = [
        &[],
        &[(Gain(A), 0.5)],
        &[(Gain(A), -0.7), (Low(A), 0.8)],
        &[(Low(A), -1.0), (Mid(A), 0.6), (High(A), 0.4)],
        &[(Low(A), 0.3), (Mid(A), -0.6), (High(A), 0.9)],
        &[(Filter(A), -0.6)],
        &[(Filter(A), 0.6), (Resonance, 1.0)],
        &[(Slider(A), 0.6), (Main, 0.7), (Blend, 0.3), (Phones, 0.8)],
        &[(Gain(A), 1.0), (Low(A), 1.0), (Mid(A), 1.0), (High(A), 1.0), (Main, 0.4), (Phones, 0.4)],
    ];
    for rate in [44_100, 48_000, 96_000, 192_000] {
        let sound = measure::hands::long_note(1000.0, 1.0, rate, rate as usize);
        for p in places {
            let out = through(&mut Mixer::new(rate), &open_with(p), &sound);
            for side in [&out.room, &out.phones] {
                let bad = noise(&side[rate as usize / 2..], rate).expect("a clear note");
                assert!(bad < -120.0, "{rate}, {p:?}: {bad}");
            }
        }
    }
}
