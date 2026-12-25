//! What a hand on a real knob adds to a low note, measured as `mixer/SPEC.md` does in "Clicks": from the converter of the
//! board, over its messages and the panel, to the card, whose callback reads the controls only once in each block.
#![allow(clippy::disallowed_macros)] // A test may print.

use board_message::mixer::{Choice, KNOBS, Key, Knob, News, PLACES};
use board_message::{Away, Flags, Why};
use mixer_bench::Heard;
use mixer_bench::measure::{click, frames, hands::long_note, ideal};
use mixer_bench::signals::Random;
use mixer_core::{Control, Frame};
use mixer_live::{LiveMixer, Source};
use mixer_panel::{HAND_MS, Marks, Micros, Panel};

const RATE: u32 = 48_000;
/// The note plays alone until then, so that the echo is full of it.
const BEFORE: f64 = 0.8;

/// How the places of a knob get to the mixer.
#[derive(Debug, Clone, Copy)]
struct Wire {
    /// Frames in one block of the card.
    block: u64,
    /// The converter trembles by up to so many places, both ways, and the board tells a place that is this far away.
    noise: usize,
    step: u16,
    /// Each message comes up to this much late.
    late: Micros,
    /// So long after the hand has begun nothing comes any more, and for how long. In seconds.
    gap: (f64, f64),
    /// The fault that was put in on purpose: the numbers of the board go to the mixer as they come, without the panel's rule
    /// for the fastest hand.
    raw: bool,
}

const PERFECT: Wire = Wire { block: 16, noise: 0, step: 1, late: 0, gap: (0.0, 0.0), raw: false };
const REAL: Wire = Wire { block: 128, noise: 3, step: 4, late: 1_000, gap: (0.0, 0.0), raw: false };

type Script = Vec<(Micros, News)>;

/// Channel A open in the room and in the headphones, all else in the middle, and these knobs elsewhere.
fn places(others: &[(Knob, u16)]) -> [u16; KNOBS] {
    let mut places = [2048; KNOBS];
    for open in [Knob::SliderA, Knob::Main, Knob::Phones] {
        places[usize::from(open.number())] = PLACES;
    }
    for &(knob, place) in [(Knob::Blend, 0), (Knob::SliderB, 0)].iter().chain(others) {
        places[usize::from(knob.number())] = place;
    }
    places
}

/// The start: Cue A on, and perhaps the effect.
fn start(others: &[(Knob, u16)], effect: Option<Choice>) -> Script {
    let choice = effect.unwrap_or(Choice { effect: 1, channel: 1 });
    let here = News::Here { again: false, waiting: 0, flags: Flags(0), places: Some(places(others)), choice, at: 0 };
    let mut script = vec![(0, here)];
    for key in [Some(Key::CueA), effect.map(|_| Key::Effect)].into_iter().flatten() {
        script.extend([(0, News::Down { key, at: 0 }), (0, News::Up { key, at: 0, why: Why::Finger })]);
    }
    script
}

fn micros(seconds: f64) -> Micros {
    (seconds * 1e6) as Micros
}

/// What the board says while one knob goes evenly from one place to another in `hand` seconds.
fn hand(wire: Wire, knob: Knob, [from, to]: [u16; 2], hand: f64) -> Script {
    let mut random = Random::new(5);
    let (mut last, mut arrived, mut script) = (from, 0, Vec::new());
    let (stops, long) = wire.gap;
    let gap = micros(BEFORE + stops)..micros(BEFORE + stops + long);
    for ms in 0..=((BEFORE + hand) * 1e3) as u64 + 5 {
        let way = ((ms as f64 / 1e3 - BEFORE) / hand).clamp(0.0, 1.0);
        let stands = f64::from(from) + (f64::from(to) - f64::from(from)) * way;
        let trembles = random.below(2 * wire.noise + 1) as f64 - wire.noise as f64;
        let place = (stands + trembles).round().clamp(0.0, PLACES.into()) as u16;
        // The board says the two ends exactly, and leaves out what is only trembling.
        if place.abs_diff(last) >= wire.step || place != last && (place == 0 || place == PLACES) {
            last = place;
            let at = ms * 1_000 + random.below(wire.late as usize + 1) as u64;
            arrived = arrived.max(if gap.contains(&at) { gap.end } else { at });
            script.push((arrived, News::Moved { knob, place, at: arrived }));
        }
    }
    script
}

/// What comes out of the card: a program gives the news to the panel and tells it the time, and the callback reads the
/// newest number of each control at the start of a block. Doubled, because the mixer halves everything.
fn heard(wire: Wire, script: &Script, note: &[Frame]) -> Heard {
    let marks = Marks::default();
    let mut panel = Panel::new(marks.clone());
    let mut live = LiveMixer::new(RATE, Source::card());
    let shared = live.shared();
    let mut turn = |control: Control, value: f32| shared.turn(control, value);
    let mut news = script.iter().peekable();
    let (mut tick, mut told, mut moved) = (0, Vec::new(), false);
    let mut heard = Heard { room: Vec::new(), phones: Vec::new() };
    for (number, note) in note.chunks_exact(wire.block as usize).enumerate() {
        let now = number as u64 * wire.block * 1_000_000 / u64::from(RATE);
        while tick <= now {
            while let Some((at, one)) = news.next_if(|(at, _)| *at <= tick) {
                panel.news(one, *at, &mut turn);
                if wire.raw {
                    panel.silent();
                    panel.tick(*at, &mut turn);
                }
            }
            // As the program does: every 10 ms, and every millisecond while something is on its way.
            if panel.is_walking() || tick % 10_000 == 0 {
                panel.tick(tick, &mut turn);
            }
            tick += 1_000;
        }
        let sound: Vec<f32> = note.iter().flat_map(|x| [x[0], x[1], 0.0, 0.0]).collect();
        let mut out = vec![0.0; sound.len()];
        live.fill(&sound, 4, &mut out, 4, now * 1_000);
        for x in out.as_chunks::<4>().0 {
            heard.room.push([x[0] * 2.0, x[1] * 2.0]);
            heard.phones.push([x[2] * 2.0, x[3] * 2.0]);
        }
        let new: Vec<f32> = live.told().map(|(_, value)| value).collect();
        moved |= now >= micros(BEFORE) && new != told;
        told = new;
    }
    assert!(moved, "nothing moved, so there was nothing to hear");
    heard
}

/// The loudest moment above 3 kHz from `BEFORE` on, in dB of a track at full volume, in the room or in the headphones.
fn loudest(wire: Wire, script: &Script, after: f64, hz: f64) -> f64 {
    let seconds = BEFORE + after;
    let note = long_note(hz, 1.0, RATE, frames(seconds, RATE));
    let heard = heard(wire, script, &note);
    piece(&heard.room).max(piece(&heard.phones))
}

fn piece(sound: &[Frame]) -> f64 {
    click(&sound[frames(BEFORE - 0.03, RATE)..], RATE).db
}

/// A perfect filter under the same hand, that nobody read in steps.
fn perfect_filter([from, to]: [u16; 2], hand: f64, after: f64, hz: f64) -> f64 {
    let note = long_note(hz, 1.0, RATE, frames(BEFORE + after, RATE));
    let place = |i: usize| {
        let way = ((i as f64 / f64::from(RATE) - BEFORE) / hand).clamp(0.0, 1.0);
        let place = (f64::from(from) + (f64::from(to) - f64::from(from)) * way) / f64::from(PLACES) * 2.0 - 1.0;
        place.signum() * ((place.abs() - 0.02) / 0.97).clamp(0.0, 1.0)
    };
    let places = ideal::follow((0..note.len()).map(place), place(0), f64::from(RATE));
    let sound = ideal::moving_filter(note.iter().map(|x| x[0].into()), places.into_iter(), ideal::lift_db(0.4), RATE);
    piece(&sound.iter().map(|x| [*x as f32; 2]).collect::<Vec<_>>())
}

/// Each knob, and where the others stand so that it is worst.
type Case = (&'static str, Knob, &'static [(Knob, u16)]);
const KNOB_CASES: [Case; 11] = [
    ("Gain", Knob::GainA, &[]),
    ("Low", Knob::LowA, &[]),
    ("Low, the others off", Knob::LowA, &[(Knob::MidA, 0), (Knob::HighA, 0)]),
    ("Mid, Low off", Knob::MidA, &[(Knob::LowA, 0)]),
    ("High", Knob::HighA, &[]),
    ("Filter", Knob::FilterA, &[]),
    ("Slider", Knob::SliderA, &[]),
    ("Main", Knob::Main, &[]),
    ("Blend", Knob::Blend, &[]),
    ("Headphones", Knob::Phones, &[]),
    ("LEVEL/DEPTH, echo on", Knob::Amount, &[]),
];

/// The worst number over both ways and two notes for each knob, and how far it is over its limit.
fn all_knobs(wire: Wire, hands: &[f64]) -> Vec<(String, f64, f64)> {
    let one = |&(name, knob, others): &Case| {
        let mut worst = (String::new(), 0.0, f64::NEG_INFINITY);
        for (way, hz, seconds) in [[0, PLACES], [PLACES, 0]]
            .into_iter()
            .flat_map(|way| [50.0, 100.0].map(|hz| (way, hz)))
            .flat_map(|(way, hz)| hands.iter().map(move |hand| (way, hz, *hand)))
        {
            let after = seconds + 0.25;
            let effect = (knob == Knob::Amount).then_some(Choice { effect: 1, channel: 1 });
            let mut others = others.to_vec();
            others.push((knob, way[0]));
            let mut script = start(&others, effect);
            script.extend(hand(wire, knob, way, seconds));
            let db = loudest(wire, &script, after, hz);
            let filter = knob == Knob::FilterA;
            // The panel makes a hand of 50 ms out of a quicker one.
            let slowest = if wire.raw { 0.0 } else { HAND_MS / 1e3 };
            let limit =
                if filter { (perfect_filter(way, seconds.max(slowest), after, hz) + 3.0).max(-80.0) } else { -80.0 };
            if db - limit > worst.2 {
                worst = (format!("{name}, {way:?}, {hz} Hz, {seconds} s"), db, db - limit);
            }
        }
        worst
    };
    std::thread::scope(|s| {
        let (first, second) = KNOB_CASES.split_at(6);
        let other = s.spawn(|| second.iter().map(one).collect::<Vec<_>>());
        let mut all: Vec<_> = first.iter().map(one).collect();
        all.extend(other.join().expect("the second half was measured"));
        all
    })
}

fn within_the_limit(wire: Wire, hands: &[f64]) {
    let all = all_knobs(wire, hands);
    for (name, db, over) in &all {
        println!("{name:<55} {db:7.1} dB, {over:+6.1} to its limit");
    }
    assert!(all.iter().all(|(_, _, over)| *over <= 0.0), "{wire:?}");
}

/// From very slow to quicker than any hand. What is quicker than the panel allows comes out as the quickest move that it does.
#[test]
fn no_hand_makes_a_click() {
    within_the_limit(REAL, &[0.001, 0.01, 0.05, 0.3, 2.0]);
}

#[test]
fn neither_the_block_nor_the_steps_are_heard() {
    within_the_limit(PERFECT, &[0.05]);
    within_the_limit(Wire { block: 256, ..REAL }, &[0.05]);
}

/// A card that asks for 10 or 21 ms of sound at once. In such a block Gain, the filter and `LEVEL/DEPTH` go to their new
/// place in steps. All other controls are quiet enough without that.
#[test]
fn a_long_block_is_not_heard() {
    for block in [480, 512, 1_024] {
        println!("{block} frames");
        within_the_limit(Wire { block, ..REAL }, &[0.001, 0.05, 0.3]);
    }
}

/// Everything that a hand did in 10 ms or in 100 ms comes at once.
#[test]
fn a_gap_makes_no_click() {
    within_the_limit(Wire { gap: (0.02, 0.01), ..REAL }, &[0.05]);
    within_the_limit(Wire { gap: (0.02, 0.1), ..REAL }, &[0.05, 0.3]);
}

/// The click that the long evenings found. The cable is out for 14 ms when a hand closes Gain in 25 ms, and the board is only
/// met again when the hand is done. So all of its way comes at once, while the high knob is up and Blend in the middle. With knobs that may go from
/// end to end in 10 ms instead of 50, this is over the limit.
#[test]
fn gain_that_closes_while_the_cable_is_out_makes_no_click() {
    let wire = Wire { block: 64, ..REAL };
    let others = [(Knob::HighA, PLACES), (Knob::Blend, 2_048)];
    let mut closed = places(&others);
    closed[usize::from(Knob::GainA.number())] = 0;
    let choice = Choice { effect: 1, channel: 1 };
    let mut worst = f64::NEG_INFINITY;
    // The board is met at any moment of the note, and of the 10 ms after which the program looks by itself.
    for half_ms in 0..40 {
        let mut script = start(&others, None);
        let out = micros(BEFORE);
        let at = out + (14 + 50) * 1_000 + half_ms * 500;
        script.push((out, News::Gone(Away::Unplugged)));
        script.push((at, News::Here { again: true, waiting: 0, flags: Flags(0), places: Some(closed), choice, at }));
        let db = loudest(wire, &script, 0.5, 50.0);
        worst = worst.max(db);
    }
    println!("Gain from the middle to 0 while the cable was out: {worst:.1} dB");
    assert!(worst < -80.0, "{worst} dB");
}

/// Without the panel's rule for the fastest hand, the measure hears a click after a gap and with a hand of 1 ms.
#[test]
fn without_the_panel_there_are_clicks() {
    for (wire, hand, bad) in [
        (Wire { gap: (0.02, 0.1), raw: true, ..REAL }, 0.05, ["Filter", "LEVEL/DEPTH"]),
        (Wire { raw: true, ..REAL }, 0.001, ["Gain", "LEVEL/DEPTH"]),
    ] {
        let all = all_knobs(wire, &[hand]);
        for (name, db, over) in &all {
            println!("without: {name:<55} {db:7.1} dB, {over:+6.1} to its limit");
        }
        for bad in bad {
            assert!(all.iter().any(|(name, _, over)| name.starts_with(bad) && *over > 3.0), "{bad} in {wire:?}");
        }
    }
}

/// The board comes back, and every knob stands at the other end: some fall at once, the others walk.
#[test]
fn a_reconnect_makes_no_click() {
    for (name, knob, others) in KNOB_CASES {
        for [from, to] in [[0, PLACES], [PLACES, 0]] {
            let effect = (knob == Knob::Amount).then_some(Choice { effect: 1, channel: 1 });
            let mut others = others.to_vec();
            others.push((knob, from));
            let mut script = start(&others, effect);
            let at = micros(BEFORE);
            others.push((knob, to));
            let choice = Choice { effect: 1, channel: 1 };
            let places = Some(places(&others));
            script.push((at - 100_000, News::Gone(Away::Unplugged)));
            script.push((at, News::Here { again: true, waiting: 0, flags: Flags(0), places, choice, at }));
            for hz in [50.0, 100.0] {
                let db = loudest(REAL, &script, 1.2, hz);
                println!("{name:<25} {from:4} to {to:4}, {hz:3} Hz: {db:7.1} dB");
                assert!(db < -80.0 || knob == Knob::FilterA && db < -70.0, "{name} from {from} to {to}: {db}");
            }
        }
    }
}

/// Buttons and switches jump, and the mixer follows them (rule 6). Two of them can move at the same moment.
#[test]
fn no_button_and_no_switch_makes_a_click() {
    let at = micros(BEFORE);
    let chosen = |effect, channel| News::Chosen { choice: Choice { effect, channel }, at };
    let press = |key| News::Down { key, at };
    let on = |effect, channel| Some(Choice { effect, channel });
    let full: &[(Knob, u16)] = &[(Knob::Amount, PLACES)];
    for (name, others, effect, news) in [
        ("Cue A off", &[][..], None, press(Key::CueA)),
        ("echo off", &[], on(1, 1), press(Key::Effect)),
        ("echo off, only the echo", full, on(1, 1), press(Key::Effect)),
        ("reverb off", &[], on(2, 1), press(Key::Effect)),
        ("echo to reverb", &[], on(1, 1), chosen(2, 1)),
        ("echo to reverb, only the effect", full, on(1, 1), chosen(2, 1)),
        ("reverb to echo, only the effect", full, on(2, 1), chosen(1, 1)),
        ("echo to a place without an effect", &[], on(1, 1), chosen(4, 1)),
        ("echo from A to B", &[], on(1, 1), chosen(1, 2)),
        ("echo from A to B, only the echo", full, on(1, 1), chosen(1, 2)),
        ("echo from B to both", &[], on(1, 2), chosen(1, 3)),
        ("echo: a longer beat", &[], on(1, 1), press(Key::Longer)),
        ("echo: TIME", &[], on(1, 1), News::Turned { clicks: 30, at }),
        ("reverb: BEAT", &[], on(2, 1), press(Key::Longer)),
    ] {
        let mut script = start(others, effect);
        script.push((at, news));
        let [low, high] = [50.0, 100.0].map(|hz| loudest(REAL, &script, 0.9, hz));
        println!("{name:<40} {low:7.1} dB at 50 Hz, {high:7.1} dB at 100 Hz");
        assert!(low.max(high) < -80.0, "{name}");
    }
}
