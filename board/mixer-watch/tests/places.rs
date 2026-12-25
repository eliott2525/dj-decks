//! How a knob is read: calm at rest, quick in a movement, fine when it is slow, exact at its ends. Three ways to do it are
//! compared, and the one in `src/place.rs` is the only one that does all four.
mod bench;

use bench::{Bench, DOWN, HOLDS, Random, TAKES, WIRE};
use board_message::mixer::{Knob, PLACES};
use board_mixer_watch::*;

/// Between two measurements of one knob, in milliseconds.
const EACH: f64 = 0.4;

trait Filter {
    fn look(&mut self, code: u16) -> u16;
}

impl Filter for Place {
    fn look(&mut self, code: u16) -> u16 {
        Place::look(self, code);
        self.told()
    }
}

/// The plain average of the last measurements, and with `MEDIAN` first the middle one of three. The same dead band.
#[derive(Default)]
struct Plain<const COUNT: usize, const MEDIAN: bool> {
    last: Vec<f64>,
    before: [u16; 2],
    told: u16,
}

impl<const COUNT: usize, const MEDIAN: bool> Filter for Plain<COUNT, MEDIAN> {
    fn look(&mut self, code: u16) -> u16 {
        if self.last.is_empty() {
            (self.before, self.told) = ([code; 2], code);
        }
        let [a, b] = self.before;
        self.before = [b, code];
        let mut three = [a, b, code];
        three.sort();
        self.last.push(f64::from(if MEDIAN { three[1] } else { code }));
        if self.last.len() > COUNT {
            self.last.remove(0);
        }
        let average = self.last.iter().sum::<f64>() / self.last.len() as f64;
        let place = right(average);
        if (place - f64::from(self.told)).abs() >= 1.5 {
            self.told = place.round() as u16;
        }
        self.told
    }
}

/// What the board should say when the hand is here.
fn right(hand: f64) -> f64 {
    let cut = f64::from(CUT);
    ((hand - cut) * 4095.0 / (4095.0 - 2.0 * cut)).clamp(0.0, 4095.0)
}

/// How often what is told changes in this many seconds at rest. Each knob gets a quarter of a second to come to rest.
fn restless(filter: &mut dyn Filter, seconds: f64, noise: f64) -> usize {
    let mut random = Random(77);
    let mut changes = 0;
    // Six knobs, each one resting at another place between two codes.
    for rest in 0..6 {
        let at = 1000.0 + 300.0 * f64::from(rest) + f64::from(rest) / 6.0;
        let mut told = None;
        for i in 0..(seconds * 1000.0 / EACH / 6.0) as usize {
            let now = filter.look((at + noise * random.noise()).round() as u16);
            if i > 625 && told.replace(now).is_some_and(|before| before != now) {
                changes += 1;
            }
        }
    }
    changes
}

/// A slider goes from end to end in 50 ms. The most by which what is told lies behind the hand, in milliseconds.
fn late(filter: &mut dyn Filter) -> f64 {
    let (mut wire, mut worst) = (0.0, 0.0f64);
    let speed = 4095.0 / 50.0;
    for i in 0..400 {
        let at = f64::from(i) * EACH - 20.0;
        let hand = (at * speed).clamp(0.0, 4095.0);
        wire = hand + (wire - hand) * (-EACH * 1000.0 / WIRE).exp();
        let told = filter.look(wire.round() as u16);
        if (0.0..50.0).contains(&at) {
            worst = worst.max((right(hand) - f64::from(told)) / speed);
        }
    }
    worst
}

/// From end to end in 40 seconds, with noise. The largest step.
fn step(filter: &mut dyn Filter, noise: f64) -> u16 {
    let mut random = Random(5);
    let mut before = None;
    let mut largest = 0;
    for i in 0..100_000 {
        let hand = f64::from(i) * 4095.0 / 100_000.0;
        let told = filter.look((hand + noise * random.noise()).round().clamp(0.0, 4095.0) as u16);
        largest = largest.max(before.replace(told).map_or(0, |before: u16| before.abs_diff(told)));
    }
    largest
}

#[test]
fn only_the_average_that_follows_the_movement_is_calm_and_quick_and_fine() {
    println!("noise of 1 code      changes in 10 minutes at rest   behind a fast slider   largest slow step");
    let row = |name: &str, filter: &mut dyn Fn() -> Box<dyn Filter>| {
        let (calm, late, step) =
            (restless(&mut *filter(), 600.0, 1.0), late(&mut *filter()), step(&mut *filter(), 1.0));
        println!("{name:<28} {calm:>12} {late:>24.2} ms {step:>18}");
        calm == 0 && late < 2.0 && step <= 2
    };
    assert!(!row("average of 4", &mut || Box::new(Plain::<4, false>::default())));
    assert!(!row("average of 16", &mut || Box::new(Plain::<16, false>::default())));
    assert!(!row("average of 64", &mut || Box::new(Plain::<64, false>::default())));
    assert!(!row("middle of 3, average of 4", &mut || Box::new(Plain::<4, true>::default())));
    assert!(!row("middle of 3, average of 32", &mut || Box::new(Plain::<32, true>::default())));
    assert!(row("follows the movement", &mut || Box::new(Place::default())));
}

/// More noise than the data sheet's 0.5 can be in a real box. This says how much is allowed.
#[test]
fn it_stays_calm_with_three_times_the_noise_of_the_data_sheet() {
    for noise in [0.5, 1.0, 1.5, 2.0, 2.5, 3.0] {
        let (changes, step) = (restless(&mut Place::default(), 600.0, noise), step(&mut Place::default(), noise));
        println!("noise {noise}: {changes} changes in 10 minutes at rest, largest slow step {step}");
        assert!(noise > 1.5 || changes == 0 && step <= 2);
    }
}

/// Hum of 50 Hz from a mains cable, on top of the noise.
#[test]
fn hum_of_two_codes_is_no_movement() {
    for hum in [1.0, 2.0, 3.0] {
        let (mut place, mut random, mut told, mut changes) = (Place::default(), Random(9), None, 0);
        for i in 0..1_500_000 {
            let wave = hum * (f64::from(i) * EACH / 20.0 * std::f64::consts::TAU).sin();
            let now = Filter::look(&mut place, (2222.4 + wave + 0.5 * random.noise()).round() as u16);
            changes += usize::from(i > 1_000 && told.replace(now).is_some_and(|before| before != now));
        }
        println!("hum of {hum}: {changes} changes in 10 minutes");
        assert!(hum > 2.0 || changes == 0);
    }
}

/// The whole board for an hour, with twice the noise of the data sheet at all 18 voltages.
#[test]
fn a_panel_that_nobody_touches_has_no_news_for_an_hour() {
    let mut bench = Bench::new(0);
    bench.noise = 1.0;
    for knob in Knob::ALL {
        let part = bench.random.part();
        *bench.volt(knob) = 4095.0 * part;
    }
    bench.run(300_000);
    let first = bench.run(20_000)[0].1;
    let mut count = 0;
    for _ in 0..3_600 {
        for (at, message) in bench.run(1_000_000) {
            let same =
                (message.places, message.choice, message.total, message.turns, message.ignored, message.flags.0 & 2)
                    == (first.places, first.choice, first.total, first.turns, first.ignored, first.flags.0 & 2);
            assert!(same, "news after {} s: {:?}, and before {:?}", at / 1_000_000, message.places, first.places);
            count += 1;
        }
    }
    println!("{count} messages in an hour, all the same");
}

/// The hand pulls a slider from end to end in `ms`. The most that the board, and then the mixer behind the cable, lies
/// behind it, in milliseconds. A message can wait for 1 ms until the computer asks for it.
fn behind(ms: f64, noise: f64) -> (f64, f64) {
    let (mut board, mut mixer) = (0.0f64, 0.0f64);
    // The looks and the hand begin at different moments.
    for start in 0..20 {
        let mut bench = Bench::new(0);
        bench.noise = noise;
        let speed = 4095.0 / ms;
        let slider = |at: f64| (at * speed).clamp(0.0, 4095.0);
        *bench.volt(Knob::SliderA) = 0.0;
        bench.run(100_000 + start * LOOK);
        let from = bench.now;
        let (mut wire, mut told, mut on_the_way) = (0.0, 0.0, Vec::new());
        for _ in 0..(ms * 10.0) as usize {
            let at = f64::from(bench.now + LOOK - from) / 1000.0;
            let hand = slider(at);
            wire = hand + (wire - hand) * (-f64::from(LOOK) / WIRE).exp();
            *bench.volt(Knob::SliderA) = wire;
            if let Some(message) = bench.look() {
                let place = f64::from(message.places[usize::from(Knob::SliderA.number())]);
                // Between two messages it gets older, and only the mixer sees that.
                board = board.max((right(hand) - place) / speed);
                on_the_way.push((at + 1.0, place));
            }
            if let Some(i) = on_the_way.iter().rposition(|(there, _)| *there <= at) {
                told = on_the_way[i].1;
            }
            mixer = mixer.max((right(hand) - told) / speed);
        }
    }
    (board, mixer)
}

#[test]
fn a_slider_is_told_less_than_3_ms_late() {
    println!("end to end in   behind in the message   behind in the mixer, with the cable");
    for ms in [50.0, 100.0, 200.0, 500.0] {
        let (board, mixer) = behind(ms, 0.5);
        println!("{ms:>7} ms {board:>17.2} ms {mixer:>20.2} ms");
        assert!(board < 3.0 && (ms > 50.0 || mixer < 3.0));
    }
}

/// Both ends of a real knob: it stops at up to 1% before the end of its track, and the converter adds up to 8 codes.
#[test]
fn both_ends_are_told_exactly_and_hold_still() {
    for left in [0.0, 41.0, 49.0, 57.0] {
        for (code, end) in [(left, 0), (4095.0 - left, PLACES)] {
            let mut bench = Bench::new(0);
            bench.noise = 1.0;
            bench.run(100_000);
            *bench.volt(Knob::LowB) = code;
            bench.run(10_000);
            let said = bench.run(2_000_000);
            assert!(said.iter().all(|(_, m)| m.places[9] == end), "{code}");
        }
    }
    // A knob that rested one step before its end and then goes there. That is less than the dead band.
    for (one, last, before, end) in [(62, 60, 1, 0), (4033, 4035, PLACES - 1, PLACES)] {
        let mut place = Place::default();
        (0..2_500).for_each(|_| place.look(one));
        assert_eq!(place.told(), before);
        (0..2_500).for_each(|_| place.look(last));
        assert_eq!(place.told(), end);
    }
    // And it moves away from the end without a jump.
    let mut place = Place::default();
    let mut told = vec![0];
    for i in 0..40_000 {
        told.push(Filter::look(&mut place, (f64::from(i) / 200.0).round() as u16));
    }
    assert!(told.windows(2).all(|two| two[1] >= two[0] && two[1] - two[0] <= 2) && told[40_000] > 100);
}

/// A worn slider: its contact lifts for 1 ms. The capacitor keeps the voltage, but the resistor to ground takes 4.4% of it in
/// that time. The slider goes down by that and is back at once. A spark is one wrong measurement, and never counts.
#[test]
fn a_contact_that_lifts_for_a_millisecond_only_dips_and_a_spark_is_no_movement() {
    let mut random = Random(3);
    let mut place = Place::default();
    let at = 3_000.3;
    (0..1_000).for_each(|_| place.look((at + 0.5 * random.noise()).round() as u16));
    let told = place.told();
    let mut deepest = told;
    for i in 0..5_000 {
        let mut held = at;
        for _ in 0..3 {
            held *= (-EACH * 1e-3 / (DOWN * HOLDS)).exp();
            held -= held * TAKES / HOLDS;
            place.look((held + 0.5 * random.noise()).round() as u16);
            assert!(place.told() <= told + 2, "contact {i} opened it");
            deepest = deepest.min(place.told());
        }
        for after in 0..200 {
            place.look((at + 0.5 * random.noise()).round() as u16);
            deepest = deepest.min(place.told());
            // 4 ms later it is where it was, within its dead band.
            assert!(after < 10 || place.told().abs_diff(told) <= 2, "{after} after {i}: {}", place.told());
        }
        if i % 3 == 0 {
            let before = place.told();
            place.look(if i % 2 == 0 { 0 } else { 4095 });
            assert_eq!(place.told(), before, "spark {i}");
            for _ in 0..200 {
                place.look((at + 0.5 * random.noise()).round() as u16);
                assert!(place.told().abs_diff(told) <= 2, "after spark {i}");
            }
        }
    }
    println!("{told} dips to {deepest}, {:.1} dB", 20.0 * (f64::from(deepest) / f64::from(told)).log10());
    assert!(f64::from(told - deepest) < 0.045 * f64::from(told));
}
