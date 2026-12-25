//! The whole board without its chip: when it speaks, what it says, and its lights.
mod bench;

use bench::Bench;
use board_message::mixer::{Choice, KEPT, KNOBS, Key, Knob, Level, Orders, PLACES};
use board_message::{Flags, Unreadable};
use board_mixer_watch::pins::{PINS, Use, gp, way};
use board_mixer_watch::*;

#[test]
fn it_is_silent_until_it_knows_where_everything_stands_and_then_speaks_every_10_ms() {
    for start in [0, u32::MAX - 50_000] {
        let mut bench = Bench::new(start);
        bench.press(Key::CueB, true);
        bench.switches(2, 3);
        *bench.volt(Knob::SliderA) = 0.0;
        *bench.volt(Knob::Main) = 4095.0;
        let said = bench.run(200_000);
        let first = said[0].0.wrapping_sub(start);
        assert!((SETTLE..=SETTLE + 2 * LOOK).contains(&first), "{first}");
        assert!(said.windows(2).all(|two| two[1].0.wrapping_sub(two[0].0) == HEARTBEAT));
        assert!(said.iter().enumerate().all(|(i, (_, m))| usize::from(m.number) == i));
        // Held since before the start: it is down, and it is no change.
        let message = said[0].1;
        assert_eq!((message.down, message.total, message.last), (1 << Key::CueB.number(), 0, [None; KEPT]));
        assert_eq!(message.choice, Choice { effect: 2, channel: 3 });
        assert!(message.flags.has(Flags::WHEEL) && !message.flags.has(Flags::ALONE));
        for knob in Knob::ALL {
            let place = message.places[usize::from(knob.number())];
            match knob {
                Knob::SliderA => assert_eq!(place, 0),
                Knob::Main => assert_eq!(place, PLACES),
                _ => assert!(place.abs_diff(2048) <= 1, "{knob:?} {place}"),
            }
        }
    }
}

#[test]
fn each_knob_and_each_button_has_its_own_number_and_its_own_wire() {
    for knob in Knob::ALL {
        let mut bench = Bench::new(0);
        bench.run(100_000);
        *bench.volt(knob) = 3000.0;
        let message = bench.run(100_000).last().unwrap().1;
        for other in Knob::ALL {
            let moved = message.places[usize::from(other.number())] > 2900;
            assert_eq!(moved, other == knob, "{knob:?} moves {other:?}");
        }
    }
    for key in pins::KEYS {
        let mut bench = Bench::new(0);
        // Between two heartbeats, so that the next message is there because of the press.
        bench.run(103_000);
        bench.press(key, true);
        let message = bench.run(1_000)[0].1;
        let change = message.last[0].unwrap();
        assert_eq!((message.down, change.number, change.down), (1 << key.number(), key.number(), true));
        assert_eq!(message.time - change.age.unwrap(), 103_000 + LOOK, "with the moment of its first touch");
        bench.press(key, false);
        assert_eq!(bench.run(20_000).last().unwrap().1.down, 0);
    }
}

#[test]
fn every_pin_is_there_once_and_its_leg_is_the_one_of_the_pico() {
    // Ground and the supplies are legs 3, 8, 13, 18, 23, 28, 30, 33 and 35 to 40.
    let legs = [1, 2, 4, 5, 6, 7, 9, 10, 11, 12, 14, 15, 16, 17, 19, 20, 21, 22, 24, 25, 26, 27, 29, 31, 32, 34];
    let gps = (0..=22).chain(26..=28);
    assert!(PINS.iter().map(|pin| (pin.gp, pin.leg)).eq(gps.zip(legs)));
    for (i, pin) in PINS.iter().enumerate().filter(|(_, pin)| pin.is != Use::Free) {
        assert!(PINS[..i].iter().all(|other| other.is != pin.is), "{} is there twice", pin.to);
    }
}

/// Six changes fit. More of them are told by the total.
#[test]
fn six_changes_go_by_unseen_and_nothing_is_lost() {
    let mut bench = Bench::new(0);
    bench.run(100_000);
    // The cable takes nothing for a while.
    let before = bench.now;
    let quiet = |bench: &mut Bench, micros: u32| {
        for _ in 0..micros / LOOK {
            bench.now += LOOK;
            bench.board.look(bench.now, &Looks { pins: bench.pins, turn: 0, codes: [[None; 3]; 2] });
        }
    };
    for key in [Key::CueA, Key::Tap, Key::Longer] {
        bench.press(key, true);
        quiet(&mut bench, 20_000);
        bench.press(key, false);
        quiet(&mut bench, 20_000);
    }
    let message = bench.board.draft().unwrap();
    assert_eq!((message.total, message.down), (6, 0));
    let list: Vec<_> = message.last.iter().flatten().map(|c| (c.number, c.down)).collect();
    let (cue, tap, longer) = (Key::CueA.number(), Key::Tap.number(), Key::Longer.number());
    assert_eq!(list, [(longer, false), (longer, true), (tap, false), (tap, true), (cue, false), (cue, true)]);
    assert_eq!(message.time - message.last[5].unwrap().age.unwrap(), before + LOOK);
}

#[test]
fn time_counts_one_for_each_click_in_both_directions() {
    let mut bench = Bench::new(0);
    bench.run(100_000);
    let turn = |bench: &mut Bench, first: Use, second: Use| {
        for (pin, high) in [(first, false), (second, false), (first, true), (second, true)] {
            bench.pin(pin, high);
            bench.run(3_000);
        }
    };
    (0..5).for_each(|_| turn(&mut bench, Use::TimeA, Use::TimeB));
    assert_eq!(bench.run(10_000)[0].1.turns, 5);
    (0..7).for_each(|_| turn(&mut bench, Use::TimeB, Use::TimeA));
    let message = bench.run(10_000)[0].1;
    assert_eq!((message.turns as i16, message.ignored), (-2, 0));
}

/// The switch opens before it closes. Its wire falls to 0 with 47 kΩ and 100 nF, and goes past other places on its way.
#[test]
fn a_turning_switch_goes_from_place_to_place_without_a_wrong_one() {
    let mut bench = Bench::new(0);
    bench.noise = 1.0;
    bench.run(100_000);
    let mut heard = vec![1];
    for place in [2, 3, 4, 5, 6, 5, 3, 1, 6, 2] {
        let from = bench.volts[pins::EFFECT.0][pins::EFFECT.1];
        for ms in 0..15 {
            bench.volts[pins::EFFECT.0][pins::EFFECT.1] = from * (-f64::from(ms) / 4.7).exp();
            heard.extend(bench.run(1_000).iter().map(|(_, m)| m.choice.effect));
        }
        bench.switches(place, 1);
        let at = bench.now;
        let said = bench.run(60_000);
        let first = said.iter().find(|(_, m)| m.choice.effect == place).unwrap().0;
        assert!((HOLD..HOLD + 1_000).contains(&(first - at)), "{}", first - at);
        heard.extend(said.iter().map(|(_, m)| m.choice.effect));
    }
    heard.dedup();
    assert_eq!(heard, [1, 2, 3, 4, 5, 6, 5, 3, 1, 6, 2]);
    // A hand stays between two places for almost a second, and the effect doesn't end. Then its wire breaks for good. The
    // second is written out here, because this must not follow a number in the program.
    bench.volts[pins::EFFECT.0][pins::EFFECT.1] = 0.0;
    assert!(bench.run(990_000).iter().all(|(_, m)| m.choice.effect == 2));
    assert_eq!(bench.run(20_000).last().unwrap().1.choice, Choice { effect: 0, channel: 1 });
}

/// The resistors below the switch against those above it, and the one to ground, each at its worst end.
#[test]
fn resistors_that_are_1_percent_off_make_no_other_place() {
    for (places, ohms) in [(3u8, 6_000.0), (6, 12_000.0)] {
        for place in 0..places {
            let below = 1000.0 * f64::from(2 * place + 1);
            for (low, high, pull) in [(0.99, 1.01, 0.95), (1.01, 0.99, 1.05)] {
                let to_ground = 1.0 / (1.0 / (below * low) + 1.0 / (47_000.0 * pull));
                let code = 4096.0 * to_ground / (to_ground + (ohms - below) * high);
                let mut switch = Switch::new(places);
                (0..100).for_each(|i| switch.look(i * 400, code.round() as u16));
                assert_eq!(switch.told(), place + 1);
                assert!((f64::from(nominal(place, places)) - code).abs() < 40.0);
            }
        }
    }
}

#[test]
fn a_converter_that_fails_is_told_and_never_moves_a_knob() {
    type Fault = fn(&mut Bench);
    let faults: [(&str, Fault); 4] = [
        ("no answer", |b| b.answers[1] = false),
        ("no supply", |b| b.volts[2] = [0.0; 8]),
        ("no reference", |b| b.volts[0] = [4095.0; 8]),
        // The wire of the question is broken and stays high: it always answers for the last way.
        ("always the same way", |b| b.volts[0] = [2048.0; 8]),
    ];
    for (name, fault) in faults {
        let mut bench = Bench::new(0);
        bench.noise = 0.5;
        for knob in Knob::ALL {
            *bench.volt(knob) = 1000.0;
        }
        bench.run(500_000);
        let (before, volts) = (bench.run(20_000)[0].1.places, bench.volts);
        fault(&mut bench);
        let at = bench.now;
        let said = bench.run(500_000);
        let lost = said.iter().find(|(_, m)| !m.flags.has(Flags::WHEEL)).expect(name).0 - at;
        assert!(lost <= 3_000, "{name}: {lost}");
        assert!(said.iter().all(|(_, m)| m.places == before), "{name}: a knob moved");
        (bench.volts, bench.answers) = (volts, [true; 3]);
        let at = bench.now;
        let said = bench.run(500_000);
        let back = said.iter().find(|(_, m)| m.flags.has(Flags::WHEEL)).expect(name).0 - at;
        assert!((19_000..=22_000).contains(&back), "{name}: {back}");
        assert!(said.iter().all(|(_, m)| m.places == before), "{name}: a knob moved");
    }
    // Not even one bad round now and then moves anything.
    let mut bench = Bench::new(0);
    bench.run(100_000);
    for _ in 0..200 {
        bench.volts[0] = [4095.0; 8];
        bench.run(400);
        bench.volts = Bench::new(0).volts;
        let said = bench.run(4_000);
        assert!(said.iter().all(|(_, m)| m.flags.has(Flags::WHEEL) && m.places == [2048; 16]));
    }
}

/// The wire from one wiper breaks. The converter brings a bit of the way before along each time, and without the resistor to
/// ground a closed slider would open by itself. With it, whatever it was goes down to 0 and stays there.
#[test]
fn a_broken_wiper_wire_closes_and_never_opens() {
    for knob in Knob::ALL {
        for from in [0.0, 1000.0, 2048.0, 3000.0, 4095.0] {
            let mut bench = Bench::new(0);
            bench.noise = 0.5;
            // The worst neighbour stands at its top. Before the first way comes the middle of the reference.
            let (converter, way) = way(knob);
            if way > 0 {
                bench.volts[converter][way - 1] = 4095.0;
            }
            *bench.volt(knob) = from;
            bench.run(500_000);
            let before = bench.run(20_000)[0].1.places;
            bench.loose = Some(knob);
            let at = bench.now;
            let number = usize::from(knob.number());
            for (now, message) in bench.run(1_000_000) {
                let place = message.places[number];
                assert!(place <= before[number] + PLACES / 100, "{knob:?} opened from {} to {place}", before[number]);
                // At most 1% after a tenth of a second, and then 0.
                assert!(now - at < 110_000 || place <= PLACES / 100, "{knob:?} is still at {place}");
                assert!(now - at < 300_000 || place == 0, "{knob:?} ends at {place}");
                let others = (0..KNOBS).filter(|i| *i != number);
                assert!(others.into_iter().all(|i| message.places[i] == before[i]), "{knob:?} moved another one");
            }
        }
    }
    // Why the resistor is there.
    let mut bench = Bench::new(0);
    (*bench.volt(Knob::FilterA), *bench.volt(Knob::SliderA)) = (4095.0, 0.0);
    (bench.loose, bench.down) = (Some(Knob::SliderA), f64::INFINITY);
    let opened = bench.run(5_000_000).last().unwrap().1.places[usize::from(Knob::SliderA.number())];
    println!("without the resistor, a closed slider stands at {opened} after 5 s");
    assert!(opened > PLACES / 2);
}

/// The ground wire of a slider breaks, and its wiper goes to the top. A second wire feels that ground, so the board says
/// that it can't read its knobs before the slider has moved.
#[test]
fn a_broken_ground_wire_opens_nothing() {
    for knob in [Knob::SliderA, Knob::SliderB, Knob::Phones] {
        for from in [0.0, 2048.0, 3500.0] {
            // At any moment between two looks at the same way.
            for start in 0..4 {
                let mut bench = Bench::new(0);
                *bench.volt(knob) = from;
                bench.run(500_000 + start * LOOK);
                let before = bench.run(20_000)[0].1.places;
                bench.volts[way(knob).0][GROUND_WAY] = 4000.0;
                let (at, mut lost) = (bench.now, None);
                // Its capacitor fills through the rest of the track, 10 kΩ at most.
                let speed = f64::from(LOOK) / (1_000.0 * (1.0 - from / 4096.0));
                for _ in 0..5_000 {
                    let volt = bench.volt(knob);
                    *volt += (4095.0 - *volt) * (1.0 - (-speed).exp());
                    let Some(message) = bench.look() else { continue };
                    assert!(message.places == before, "{knob:?} moved");
                    if !message.flags.has(Flags::WHEEL) {
                        lost.get_or_insert(bench.now - at);
                    }
                }
                assert!(lost.unwrap() <= 3_000, "{knob:?}: {lost:?}");
            }
        }
    }
}

#[test]
fn a_moving_slider_is_told_every_millisecond_and_a_request_at_once() {
    let mut bench = Bench::new(0);
    bench.run(100_000);
    let mut times = Vec::new();
    for i in 0..500 {
        *bench.volt(Knob::SliderB) = 1000.0 + 5.0 * f64::from(i);
        times.extend(bench.look().map(|_| bench.now));
    }
    assert!(times.len() >= 45, "{}", times.len());
    assert!(times.windows(2).all(|two| two[1] - two[0] >= MOVING_BEAT), "never more often than USB can take it");
    bench.run(100_000);
    bench.orders(Orders { request: 300, ..Orders::default() });
    assert_eq!(bench.run(LOOK)[0].1.reply, 300);
}

fn is_on(lights: u64, light: u32) -> bool {
    lights >> light & 1 == 1
}

#[test]
fn the_columns_show_what_a_djm_shows() {
    let decibels = |db: i32| Level((120 + 2 * db) as u8);
    // The lights of a column are 3 dB apart. This is how many are on.
    for (db, strip, room) in [
        (-60, 0, 0),
        (-34, 0, 0),
        (-33, 0, 1),
        (-30, 1, 2),
        (-1, 10, 11),
        (0, 11, 12),
        (9, 14, 15),
        (12, 15, 15),
        (60, 15, 15),
    ] {
        let lights = columns([decibels(db); 4]);
        for (column, count) in [(0, strip), (1, strip), (2, room), (3, room)] {
            let bits = lights >> (16 * column) & 0xffff;
            assert_eq!(bits, (1 << count) - 1, "{db} dB in column {column}, and always from the bottom");
        }
    }
    // One half decibel below, a light is dark.
    assert_eq!(columns([Level(59), Level(60), Level(53), Level(54)]), 1 << 16 | 1 << 48);
}

#[test]
fn the_lights_follow_the_mixer_and_those_of_the_buttons_blink_when_it_is_silent() {
    let (cue_a, cue_b, effect, columns_at_0) = (15, 31, 47, columns([Level(120); 4]));
    let mut bench = Bench::new(0);
    bench.run(100_000);
    assert_eq!(bench.board.lights(), 0, "dark until the mixer speaks");
    let bit = |key: Key| 1u16 << key.number();
    let orders = Orders {
        request: 5,
        on: bit(Key::CueA) | bit(Key::Effect) | bit(Key::Tap),
        blink: bit(Key::Effect),
        levels: [Level(120); 4],
        held: 1,
        ..Orders::default()
    };
    let mut seen = Vec::new();
    for _ in 0..10 {
        bench.orders(orders);
        assert!(bench.run(100_000).iter().all(|(_, m)| !m.flags.has(Flags::ALONE)));
        seen.push(bench.board.lights());
    }
    let always = columns_at_0 | 1 << cue_a | 1 << LIMITER;
    assert!(seen.iter().all(|lights| lights & !(1 << effect) == always), "the light of TAP isn't there");
    assert!(seen.iter().any(|l| is_on(*l, effect)) && seen.iter().any(|l| !is_on(*l, effect)));
    assert!(bench.board.told().is_some());

    // The mixer's program stops.
    assert!(bench.run(NO_ORDERS - 100_000 - 10_000).iter().all(|(_, m)| !m.flags.has(Flags::ALONE)));
    assert!(bench.run(20_000).last().unwrap().1.flags.has(Flags::ALONE));
    assert!(bench.board.told().is_none());
    let mut seen: Vec<u64> = (0..10).map(|_| (bench.run(100_000), bench.board.lights()).1).collect();
    seen.sort();
    seen.dedup();
    assert_eq!(seen, [0, 1 << cue_a | 1 << cue_b | 1 << effect]);
    // Orders of the button board change nothing. Then the mixer comes back.
    assert_eq!(bench.board.orders(bench.now, &[1; 8]), Err(Unreadable::Length(8)));
    assert_eq!(bench.board.orders(bench.now, &[1; Orders::SIZE]), Err(Unreadable::Version(1)));
    assert!(bench.board.told().is_none());
    bench.orders(Orders { held: 0, ..orders });
    assert!(!bench.run(LOOK)[0].1.flags.has(Flags::ALONE));
    assert_eq!(bench.board.lights() & !(1 << effect), columns_at_0 | 1 << cue_a);
}

#[test]
fn the_pins_of_one_kind_lie_side_by_side() {
    // The chip reads the three answers in one go.
    assert_eq!([0, 1, 2].map(|i| gp(Use::Answer(i))), [16, 17, 18]);
}
