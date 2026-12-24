//! The filter knob against rules 30 to 35 of `mixer/SPEC.md`.

use mixer_bench::measure::curve::{answer, curve, point, quarter_turn, spread};
use mixer_bench::measure::ideal::{self, Scale};
use mixer_bench::measure::{db, frames, knob, open_with, through};
use mixer_bench::{at, signals};
use mixer_core::{Channel, Control, Mixer};

use Control::*;

const A: Channel = Channel::A;
const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];
const FLOOR: f64 = -60.0;

/// Every place and rate, or fewer on a small machine.
fn full() -> bool {
    std::env::var("MIXER_FULL").is_ok_and(|v| v == "1")
}

fn rates() -> Vec<u32> {
    if full() { RATES.to_vec() } else { vec![44_100, 96_000] }
}

/// The edge and the volume there, for a place of the knob.
fn edge(rate: u32, place: f64, setting: f64) -> (f64, f64) {
    let heard = answer(&mut Mixer::new(rate), &[(Filter(A), knob(place)), (Resonance, setting)], 1.0);
    let wanted = ideal::edge(place);
    let found = quarter_turn(&heard, wanted / 1.5, (wanted * 1.5).min(0.499 * f64::from(rate)), rate);
    found.unwrap_or_else(|| panic!("{rate}, {place}: no edge near {wanted}"))
}

#[test]
fn the_edge_moves_the_same_number_of_octaves_everywhere() {
    for rate in rates() {
        for i in (5..=50).step_by(if full() { 1 } else { 5 }) {
            for place in [f64::from(i) / 50.0, -f64::from(i) / 50.0] {
                let (hz, wanted) = (edge(rate, place, 0.4).0, ideal::edge(place));
                assert!((hz / wanted - 1.0).abs() < 0.03, "{rate}, {place}: {hz}, not {wanted}");
            }
        }
    }
    assert_eq!([-1.0, 1.0].map(|p| edge(48_000, p, 0.4).0.round()), [80.0, 10_000.0]);
}

#[test]
fn the_slope_and_the_lift_follow_the_curve() {
    let hz = spread(20.0, 20_000.0, 80);
    for rate in rates() {
        for setting in [0.0, 0.4, 0.7, 1.0] {
            // The setting is a knob without a middle, so its ends count from 0.01 on.
            let lift = ideal::lift_db(((setting - 0.01_f64) / 0.98).clamp(0.0, 1.0));
            for place in [-1.0, -0.8, -0.6, -0.4, -0.3, 0.3, 0.4, 0.6, 0.8, 1.0] {
                let points = curve(&mut Mixer::new(rate), &[(Filter(A), knob(place)), (Resonance, setting)], &hz, 1.0);
                for p in points {
                    let wanted = |s| db(ideal::filter(ideal::edge(place), lift, place < 0.0, p.hz, s));
                    let (there, bent, plain) = (p.db(), wanted(Scale::Bent(rate)), wanted(Scale::Plain));
                    let on = format!("{rate}, setting {setting}, place {place}, {:.0} Hz: {there}", p.hz);
                    assert!((there.max(FLOOR) - bent.max(FLOOR)).abs() < 0.5, "{on}, not {bent}");
                    // Without a rate, and far enough from half of it.
                    if p.hz < f64::from(rate) / 8.0 && ideal::edge(place) < f64::from(rate) / 8.0 {
                        assert!(there.max(FLOOR) < plain.max(FLOOR) + 0.5, "{on}, over {plain}");
                    }
                }
            }
        }
    }
}

#[test]
fn the_normal_lift_is_3_db_and_the_setting_goes_from_minus_3_to_12() {
    for place in [-1.0, -0.5, -0.31, 0.31, 0.5, 1.0] {
        for (setting, wanted) in [(0.0, -3.0), (0.4, 3.0), (1.0, 12.0)] {
            let lift = edge(48_000, place, setting).1;
            assert!((lift - wanted).abs() < 0.5, "{place}, setting {setting}: {lift}");
        }
    }
}

#[test]
fn the_lift_grows_until_30_percent_of_the_way() {
    for side in [-1.0, 1.0] {
        let way: Vec<f64> = (9..=40).map(|i| edge(48_000, side * f64::from(i) / 100.0, 0.4).1).collect();
        assert!(way[0] < -2.5, "no lift at the start: {}", way[0]);
        assert!(way.windows(2).all(|w| w[1] > w[0] - 0.001), "it only grows: {way:?}");
        // Place 0.30 is number 21.
        assert!((way[21] - way[31]).abs() < 0.01, "complete at 30%: {} and {}", way[21], way[31]);
        assert!(way[21] - way[19] > 0.02, "and not long before: {} and {}", way[19], way[21]);
    }
}

#[test]
fn in_the_first_8_percent_it_only_fades_in() {
    for rate in rates() {
        for (side, end) in [(-1.0, 20_000.0), (1.0, 20.0)] {
            let mut before = 0.0;
            for i in 1..=40 {
                let place = side * f64::from(i) / 500.0;
                let heard = answer(&mut Mixer::new(rate), &[(Filter(A), knob(place))], 1.0);
                let there = point(&heard, end, rate).db();
                assert!(there < before + 1e-6 && there > before - 0.25, "{rate}, {place}: from {before} to {there}");
                before = there;
                // Two octaves inside, nobody hears it.
                for hz in [80.0, 1_000.0, 5_000.0] {
                    let level = point(&heard, hz, rate).db();
                    assert!(level.abs() < 0.2, "{rate}, {place}, {hz} Hz: {level}");
                }
            }
            // At the end of the fade the filter is complete, without a lift. Its slope is steep there, so the level is read at
            // its own edge, which may be 3% away.
            let (hz, lift) = edge(rate, side * 0.0801, 0.4);
            assert!((hz / end - 1.0).abs() < 0.03 && (lift + 3.0).abs() < 0.2, "{rate}: {lift} at {hz} Hz");
        }
    }
}

#[test]
fn a_jump_through_the_middle_ends_exactly_at_the_other_side() {
    for (from, to) in [(-1.0, 1.0), (1.0, -1.0), (1.0, 0.0), (-1.0, 0.0)] {
        let rate = 48_000;
        let sound = signals::noise(9, 0.5, frames(3.0, rate));
        let mut moves = open_with(&[(Filter(A), from)]);
        moves.push(at(frames(0.5, rate), Filter(A), to as f32));
        let moved = through(&mut Mixer::new(rate), &moves, &sound).room;
        let still = through(&mut Mixer::new(rate), &open_with(&[(Filter(A), to)]), &sound).room;
        let away = moved.iter().zip(&still).skip(frames(2.0, rate)).map(|(a, b)| f64::from((a[0] - b[0]).abs()));
        let away = away.fold(0.0, f64::max);
        assert!(away < 1e-6, "from {from} to {to}: {away} away from a filter that always stood there");
        if to == 0.0 {
            // 30 ms after the move, the middle changes no bit.
            let from = frames(0.5325, rate);
            assert!(moved[from..] == sound[from..], "from {from}: the middle isn't exact");
        }
    }
}
