//! The three EQ knobs against the curves that the words of `mixer/SPEC.md` ask for, rules 20 to 27.

use mixer_bench::measure::curve::{Point, answer, curve, point, spread};
use mixer_bench::measure::ideal::{self, Scale};
use mixer_bench::measure::{db, from_db, knob};
use mixer_core::{Channel, Control, Mixer};

use Control::*;

const A: Channel = Channel::A;
const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];
/// Below this both count as off. What is left there is far below the music, and no rule says how far.
const FLOOR: f64 = -60.0;

type Ideal = fn(f64, f64, Scale) -> f64;
/// The knob, a frequency in the middle of its part, and its curve.
const KNOBS: [(Control, f64, Ideal); 3] =
    [(Low(A), 20.0, ideal::bass), (Mid(A), 707.0, ideal::middle), (High(A), 20_000.0, ideal::treble)];

fn measured(rate: u32, places: &[(Control, f64)], hz: &[f64]) -> Vec<Point> {
    curve(&mut Mixer::new(rate), places, hz, 0.2)
}

fn level(places: &[(Control, f64)], hz: f64) -> f64 {
    measured(48_000, places, &[hz])[0].db()
}

/// The target of the spec is 0.5 dB, up to 8 kHz at the low rates and 20 kHz at the high ones. "The calculated curve" is
/// read in two ways. As a filter without a rate, 0.5 dB holds as far down as -15 dB, and below that the mixer may be quieter
/// and never louder: near half the rate, every digital filter gets steeper. As a filter that is built for this rate, 0.5 dB holds everywhere, up to 20 kHz at every rate.
fn near(points: &[Point], rate: u32, on: &str, wanted: impl Fn(f64, Scale) -> f64) {
    let top = if rate < 96_000 { 8_000.0 } else { 20_000.0 };
    for p in points {
        let (plain, bent) = (db(wanted(p.hz, Scale::Plain)), db(wanted(p.hz, Scale::Bent(rate))));
        let there = p.db();
        assert!((there.max(FLOOR) - bent.max(FLOOR)).abs() < 0.5, "{on}, {rate}, {:.0} Hz: {there}, not {bent}", p.hz);
        if p.hz <= top {
            assert!(there.max(FLOOR) < plain.max(FLOOR) + 0.5, "{on}, {rate}, {:.0} Hz: {there}, over {plain}", p.hz);
            assert!(plain < -15.0 || there > plain - 0.5, "{on}, {rate}, {:.0} Hz: {there}, under {plain}", p.hz);
        }
    }
}

#[test]
fn one_knob_follows_its_curve() {
    let hz = spread(20.0, 20_000.0, 120);
    for rate in RATES {
        for (control, own, ideal) in KNOBS {
            for place in [-1.0, -0.9, -0.75, -0.5, -0.25, 0.25, 0.5, 0.75, 1.0] {
                let points = measured(rate, &[(control, knob(place))], &hz);
                // Between the places that rule 22 names, the volume of the part itself is taken as it is.
                let g = match place {
                    -1.0 => 0.0,
                    1.0 => from_db(6.0),
                    _ => measured(rate, &[(control, knob(place))], &[own])[0].volume,
                };
                near(&points, rate, &format!("{control:?} at {place}"), |hz, scale| ideal(g, hz, scale));
            }
        }
    }
}

#[test]
fn the_ends_of_a_knob() {
    for (control, own, _) in KNOBS {
        let right = level(&[(control, 1.0)], own);
        assert!((right - 6.0).abs() < 0.1, "{control:?}: {right}");
        assert!(level(&[(control, -1.0)], own) < -50.0, "{control:?}");
    }
    for (control, hz) in [(Low(A), 200.0), (High(A), 2_500.0), (Mid(A), 200.0), (Mid(A), 2_500.0)] {
        let edge = level(&[(control, -1.0)], hz);
        assert!((edge + 3.01).abs() < 0.1, "{control:?} at {hz}: {edge}");
    }
}

#[test]
fn half_to_the_left_is_minus_12_db() {
    for (control, own, _) in KNOBS {
        let half = level(&[(control, knob(-0.5))], own);
        assert!((half + 12.0).abs() < 0.5, "{control:?}: {half}");
    }
}

/// Rule 22: next to parts that are halfway down themselves, a knob is at most half a dB from its number.
#[test]
fn neighbours_halfway_down_move_a_knob_by_half_a_db_at_most() {
    let mut worst = (0.0, String::new());
    for (i, (control, own, _)) in KNOBS.iter().enumerate() {
        for place in [-0.5, 0.0, 0.5, 1.0] {
            // What the knob asks for: all three at its place.
            let wanted = level(&KNOBS.map(|k| (k.0, knob(place))), 707.0);
            for neighbours in [[-0.5, -0.5], [-0.5, 0.0], [0.0, -0.5], [-0.7, -0.3], [-0.3, 0.5]] {
                let mut all = vec![(*control, knob(place))];
                let others = KNOBS.iter().enumerate().filter(|(j, _)| *j != i);
                all.extend(others.zip(neighbours).map(|((_, k), p)| (k.0, knob(p))));
                // What the neighbours let through at this frequency, by their own curves, is less than 0.01 dB.
                let away = (level(&all, *own) - wanted).abs();
                if away > worst.0 {
                    worst = (away, format!("{control:?} at {place} beside {neighbours:?}"));
                }
            }
        }
    }
    println!("worst: {worst:?}");
    assert!(worst.0 <= 0.5, "{worst:?}");
}

/// Rule 5: an EQ knob is exactly at its place 45 ms after the move. In the middle that means every bit of the sound. What the
/// filter still remembers from before is not added any more then.
#[test]
fn a_knob_that_comes_back_to_the_middle_changes_no_bit_after_45_ms() {
    for rate in RATES {
        let sound = mixer_bench::signals::noise(8, 0.5, rate as usize / 2);
        for (control, _, _) in KNOBS {
            for from in [-1.0, 1.0] {
                let mut moves = mixer_bench::measure::open_with(&[(control, from)]);
                moves.push(mixer_bench::at(9_600, control, 0.0));
                let out = mixer_bench::measure::through(&mut Mixer::new(rate), &moves, &sound).room;
                let exact = 9_600 + mixer_bench::measure::frames(0.0455, rate);
                assert!(out[exact..] == sound[exact..], "{rate}: {control:?} from {from}");
            }
        }
    }
}

#[test]
fn a_knob_only_moves_its_own_part() {
    for place in [-1.0, -0.5, 0.5, 1.0] {
        for (i, (control, _, _)) in KNOBS.iter().enumerate() {
            for (j, (_, other, _)) in KNOBS.iter().enumerate() {
                let there = level(&[(*control, knob(place))], *other);
                assert!(i == j || there.abs() < 0.2, "{control:?} at {place}: {there} at {other} Hz");
            }
        }
    }
}

#[test]
fn two_knobs_at_their_ends_are_both_curves_together() {
    let hz = spread(20.0, 20_000.0, 80);
    for rate in RATES {
        for (low, high) in [(-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            let volume = |v: f64| if v < 0.0 { 0.0 } else { from_db(6.0) };
            let points = measured(rate, &[(Low(A), low), (High(A), high)], &hz);
            near(&points, rate, &format!("bass {low}, treble {high}"), |hz, scale| {
                ideal::bass(volume(low), hz, scale) * ideal::treble(volume(high), hz, scale)
            });
        }
    }
}

#[test]
fn all_three_at_the_same_place_only_change_the_volume() {
    for rate in RATES {
        for place in [-0.95, -0.8, -0.5, -0.2, 0.0, 0.3, 0.7, 1.0] {
            let v = knob(place);
            let heard = answer(&mut Mixer::new(rate), &[(Low(A), v), (Mid(A), v), (High(A), v)], 0.2);
            let rest = heard[1..].iter().fold(0.0, |m: f64, x| m.max(x.abs()));
            assert!(rest < 1e-6 * heard[0], "{rate}, {place}: {rest} comes after the impulse");
            let wanted = match place {
                0.0 => Some(0.0),
                1.0 => Some(6.0),
                -0.5 => Some(-12.0),
                _ => None,
            };
            assert!(wanted.is_none_or(|w| (db(heard[0]) - w).abs() < 0.5), "{rate}, {place}: {}", db(heard[0]));
        }
        let off = answer(&mut Mixer::new(rate), &[(Low(A), -1.0), (Mid(A), -1.0), (High(A), -1.0)], 0.2);
        assert!(off.iter().all(|x| *x == 0.0), "{rate}: all three at the left end is exact silence");
    }
}

#[test]
fn two_knobs_off_leave_only_the_third_part() {
    let hz = spread(20.0, 20_000.0, 150);
    for rate in RATES {
        for (part, off) in [[Mid(A), High(A)], [Low(A), High(A)], [Low(A), Mid(A)]].into_iter().enumerate() {
            let points = measured(rate, &off.map(|c| (c, -1.0)), &hz);
            near(&points, rate, &format!("only part {part}"), |hz, scale| ideal::only(part, hz, scale));
            let loudest = points.iter().map(|p| p.db()).fold(f64::NEG_INFINITY, f64::max);
            assert!(loudest < 0.01, "{rate}, only part {part}: {loudest} sticks out");
        }
    }
}

/// The places of each knob: 9 and two more in the full size, 5 and two more on a small machine.
fn places() -> Vec<f64> {
    let count: usize = if std::env::var("MIXER_FULL").is_ok_and(|v| v == "1") { 9 } else { 5 };
    (0..count).map(|i| i as f64 * 2.0 / (count - 1) as f64 - 1.0).chain([-0.97, 0.03]).collect()
}

/// Rule 25. The volume that a knob asks for is what all three give when they stand at its place (rule 23).
#[test]
fn it_is_never_louder_than_its_loudest_knob() {
    let hz = spread(20.0, 20_000.0, 60);
    let places = places();
    let volume =
        |p: f64| answer(&mut Mixer::new(48_000), &[(Low(A), knob(p)), (Mid(A), knob(p)), (High(A), knob(p))], 0.01)[0];
    let volumes: Vec<f64> = places.iter().map(|p| volume(*p)).collect();
    let mut worst = (f64::NEG_INFINITY, [0.0; 3]);
    for (rate, step) in [(48_000, 1), (44_100, 7), (96_000, 7), (192_000, 7)] {
        let all = (0..places.len().pow(3)).step_by(step);
        for i in all {
            let n = places.len();
            let at = [i / n / n, i / n % n, i % n];
            let loudest = at.iter().map(|&k| volumes[k]).fold(0.0, f64::max);
            if loudest == 0.0 {
                continue;
            }
            let [low, mid, high] = at.map(|k| knob(places[k]));
            let heard = answer(&mut Mixer::new(rate), &[(Low(A), low), (Mid(A), mid), (High(A), high)], 0.06);
            for &hz in &hz {
                let over = point(&heard, hz, rate).db() - db(loudest);
                if over > worst.0 {
                    worst = (over, at.map(|k| places[k]));
                }
            }
        }
    }
    println!("loudest: {:.4} dB over the loudest knob at {:?}", worst.0, worst.1);
    assert!(worst.0 < 0.01, "{} dB over the loudest knob at {:?}", worst.0, worst.1);
}

#[test]
fn how_far_off_is_off() {
    for rate in RATES {
        let off = |control, hz: &[f64]| {
            measured(rate, &[(control, -1.0)], hz).iter().map(|p| p.db()).fold(f64::NEG_INFINITY, f64::max)
        };
        for (octaves, wanted) in [(1, -24.0), (2, -48.0), (3, -72.0)] {
            let away = f64::from(1 << octaves);
            let bass = off(Low(A), &spread(20.0, 200.0 / away, 10));
            assert!(bass <= wanted, "{rate}: bass {octaves} octaves down: {bass}");
            let treble = off(High(A), &spread(2_500.0 * away, 20_000.0, 10));
            assert!(treble <= wanted, "{rate}: treble {octaves} octaves up: {treble}");
        }
        let middle = off(Mid(A), &spread(700.0, 1_000.0, 40));
        assert!(middle <= -50.0, "{rate}: middle: {middle}");
        let wide = off(Mid(A), &spread(300.0, 1_650.0, 80));
        assert!(wide <= -18.0, "{rate}: middle, all of it: {wide}");
    }
}

#[test]
fn with_the_setting_off_one_knob_stops_at_minus_26_db() {
    for (control, own, _) in KNOBS {
        let left = level(&[(control, -1.0), (Kill, 0.0)], own);
        assert!((left + 26.0).abs() < 0.5, "{control:?}: {left}");
    }
}

#[test]
fn with_the_setting_off_all_three_stop_at_minus_26_db() {
    for hz in [20.0, 200.0, 707.0, 2_500.0, 20_000.0] {
        let left = level(&[(Low(A), -1.0), (Mid(A), -1.0), (High(A), -1.0), (Kill, 0.0)], hz);
        assert!((left + 26.0).abs() < 0.1, "{hz}: {left}");
    }
}
