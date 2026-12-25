//! The whole way: what the board says, the panel, and the mixer behind its card. `mixer/SPEC.md`, "What a leak is", and rules
//! 120 to 127. Each check also runs with a fault that was put in on purpose, and must find it.
#![allow(clippy::disallowed_macros)] // A test may print.

use board_message::mixer::{Choice, Fault, KNOBS, Key, Knob, News, PLACES};
use board_message::{Away, Flags, Why};
use mixer_bench::signals::Random;
use mixer_core::{Channel, Control};
use mixer_live::{LiveMixer, Source};
use mixer_panel::{Marks, Panel};
use std::cell::Cell;

const RATE: u64 = 48_000;
const BLOCK: usize = 128;
/// From the news of a closed slider until the last bit of its channel is gone: the panel moves no faster than a hand of 50
/// ms, the mixer needs 30 ms (rule 5), the card asks once in each block, and the news may wait 1 ms.
const CLOSED_MS: u64 = 85;

/// What is wrong on purpose.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Wrong {
    Nothing,
    /// Both sliders are open before anybody has said so.
    OpenAtStart,
    /// After the board was away, everything jumps to the hand.
    NoWalk,
    /// Everything walks, also what gets quieter.
    SlowClosing,
    /// A walk goes on while nobody knows where the hand is.
    WalksAlone,
    /// Cue, effect and tempo are lost with the cable.
    Forgets,
    /// A press that is told twice counts twice.
    TwoPresses,
    /// The headphones volume also moves the volume of the room.
    PhonesInTheRoom,
}

type Script = Vec<(u64, News)>;
type Input = dyn Fn(u64) -> [f32; 4] + Sync;

struct Played {
    /// Four numbers for each frame: the room, then the headphones.
    out: Vec<f32>,
    /// Where the mixer had slider A and slider B in each block.
    sliders: Vec<[f32; 2]>,
}

impl Played {
    /// The numbers of the room, or of the headphones, from a moment on.
    fn from(&self, ms: u64, phones: bool) -> impl Iterator<Item = u32> {
        let skip = (ms * RATE / 1_000) as usize;
        let side = if phones { 2..4 } else { 0..2 };
        self.out
            .as_chunks::<4>()
            .0
            .iter()
            .skip(skip)
            .flat_map(move |frame| frame[side.clone()].iter().map(|x| x.to_bits()))
    }
}

/// Plays a script of news, with its moments in ms. `input` gives both channels for each frame.
fn play(script: &Script, input: &Input, ms: u64, wrong: Wrong) -> Played {
    let mut live = LiveMixer::new(RATE as u32, Source::card());
    let shared = live.shared();
    let mut panel = Panel::new(Marks::default());
    let mut slow = [0.0_f32; 2];
    let aim = [const { Cell::new(0.0_f32) }; 2];
    let mut turn = |control: Control, value: f32| match control {
        Control::Slider(c) if wrong == Wrong::SlowClosing => aim[usize::from(c == Channel::B)].set(value),
        Control::Phones if wrong == Wrong::PhonesInTheRoom => {
            shared.turn(Control::Phones, value);
            shared.turn(Control::Main, value);
        }
        _ => shared.turn(control, value),
    };
    if wrong == Wrong::OpenAtStart {
        for control in [Control::Slider(Channel::A), Control::Main] {
            turn(control, 1.0);
        }
    }
    let blocks = ms * RATE / 1_000 / BLOCK as u64;
    let mut played = Played { out: Vec::new(), sliders: Vec::new() };
    let (mut sound, mut out) = (vec![0.0; BLOCK * 4], vec![0.0; BLOCK * 4]);
    let (mut news, mut tick) = (script.iter().peekable(), 0);
    for block in 0..blocks {
        let now = block * BLOCK as u64 * 1_000 / RATE;
        while tick <= now {
            while let Some((_, n)) = news.next_if(|(at, _)| *at <= tick) {
                let at = tick * 1_000;
                match n {
                    News::Gone(_) | News::Fault(Fault::NoKnobs) if wrong == Wrong::WalksAlone => {}
                    News::Gone(_) if wrong == Wrong::Forgets => panel = Panel::new(Marks::default()),
                    _ => panel.news(n, at, &mut turn),
                }
                match n {
                    News::Here { again: true, .. } if wrong == Wrong::NoWalk => panel.silent(),
                    News::Down { key, at } if wrong == Wrong::TwoPresses => {
                        panel.news(&News::Up { key: *key, at: *at, why: Why::Finger }, *at, &mut turn);
                        panel.news(n, *at, &mut turn);
                    }
                    _ => {}
                }
            }
            panel.tick(tick * 1_000, &mut turn);
            tick += 1;
        }
        if wrong == Wrong::SlowClosing {
            for ((now, to), c) in slow.iter_mut().zip(&aim).zip(Channel::ALL) {
                *now = to.get().max(*now - BLOCK as f32 / RATE as f32);
                shared.turn(Control::Slider(c), *now);
            }
        }
        for (i, frame) in sound.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *frame = input(block * BLOCK as u64 + i as u64);
        }
        live.fill(&sound, 4, &mut out, 4, block * BLOCK as u64 * 1_000_000_000 / RATE);
        played.out.extend_from_slice(&out);
        let mut sliders = [0.0; 2];
        for (control, value) in live.told() {
            if let Control::Slider(c) = control {
                sliders[usize::from(c == Channel::B)] = value;
            }
        }
        played.sliders.push(sliders);
    }
    played
}

/// Noise that is the same at the same frame, always. From `after` on, channel B gets what `other` says.
fn noise(after: u64, other: impl Fn(u64) -> f32 + Sync) -> impl Fn(u64) -> [f32; 4] + Sync {
    move |frame| {
        let mut random = Random::new(frame);
        let [a, b, c, d] = [0; 4].map(|_| random.signed() * 0.5);
        if frame < after * RATE / 1_000 { [a, b, c, d] } else { [a, b, other(frame), -other(frame)] }
    }
}

/// Everything in the middle, A and all volumes open, half an effect, on both channels.
fn places(sliders: [u16; 2]) -> [u16; KNOBS] {
    let mut places = [2048; KNOBS];
    let [a, b] = sliders;
    let at = [(Knob::SliderA, a), (Knob::SliderB, b), (Knob::Main, PLACES), (Knob::Phones, PLACES), (Knob::Blend, 0)];
    for (knob, place) in at {
        places[usize::from(knob.number())] = place;
    }
    places
}

fn here(ms: u64, places: Option<[u16; KNOBS]>) -> (u64, News) {
    let choice = Choice { effect: 1, channel: 3 };
    (ms, News::Here { again: ms > 0, waiting: 0, flags: Flags(0), places, choice, at: ms * 1_000 })
}

fn gone(ms: u64) -> (u64, News) {
    (ms, News::Gone(Away::Unplugged))
}

fn moved(ms: u64, knob: Knob, place: u16) -> (u64, News) {
    (ms, News::Moved { knob, place, at: ms * 1_000 })
}

fn down(ms: u64, key: Key) -> (u64, News) {
    (ms, News::Down { key, at: ms * 1_000 })
}

fn up(ms: u64, key: Key) -> (u64, News) {
    (ms, News::Up { key, at: ms * 1_000, why: Why::Finger })
}

fn check(what: bool, why: impl Into<String>) -> Result<(), String> {
    if what { Ok(()) } else { Err(why.into()) }
}

/// Plays the script twice, and B gets another sound from `closed` ms on. The room must be the same in every bit from the
/// start to the end. The headphones, where B is cued, must not, or the test hears nothing.
fn twins(script: &Script, closed: u64, ms: u64, wrong: Wrong) -> Result<(), String> {
    let from = closed + CLOSED_MS;
    let one = play(script, &noise(from, |_| f32::NAN), ms, wrong);
    let two = play(script, &noise(from, |frame| Random::new(!frame).signed()), ms, wrong);
    let differs = one.from(0, false).zip(two.from(0, false)).position(|(a, b)| a != b);
    check(differs.is_none(), format!("the room differs from number {differs:?} on, B was closed at {closed} ms"))
}

// ---- The checks

/// The board needs a while, and then says its knobs one after the other.
fn silent_until_the_hands_are_known(wrong: Wrong) -> Result<(), String> {
    let mut script = vec![here(100, None)];
    let open = places([PLACES; 2]);
    script.extend(Knob::ALL.into_iter().zip(open).map(|(knob, place)| moved(400, knob, place)));
    let played = play(&script, &noise(0, |_| 0.7), 600, wrong);
    let early = played.out[..400 * RATE as usize / 1_000 * 4].iter().filter(|x| **x != 0.0).count();
    check(early == 0, format!("{early} numbers before the hands were known"))?;
    check(played.from(500, false).any(|x| x << 1 != 0), "nothing is heard afterwards")
}

/// Both channels are open, with the echo on both. The cable comes out, and somebody closes B before it is back.
fn closed_while_away_is_closed(wrong: Wrong) -> Result<(), String> {
    let script = vec![
        here(0, Some(places([PLACES; 2]))),
        down(50, Key::CueB),
        up(150, Key::CueB),
        down(200, Key::Effect),
        gone(800),
        here(1_200, Some(places([PLACES, 0]))),
    ];
    twins(&script, 1_200, 5_000, wrong)
}

fn a_gap_changes_no_bit(wrong: Wrong) -> Result<(), String> {
    let still = vec![
        here(0, Some(places([PLACES, 1_000]))),
        down(20, Key::CueB),
        up(60, Key::CueB),
        down(80, Key::Effect),
        up(120, Key::Effect),
    ];
    let mut away = still.clone();
    away.extend([gone(500), here(1_500, Some(places([PLACES, 1_000])))]);
    let input = noise(u64::MAX / RATE, |_| 0.0);
    let same = play(&still, &input, 2_500, Wrong::Nothing).out == play(&away, &input, 2_500, wrong).out;
    check(same, "the sound isn't the same as without the gap")
}

/// B was closed, and is found open. It never gets louder faster than from end to end in a second.
fn what_gets_louder_walks(wrong: Wrong) -> Result<(), String> {
    let script = vec![here(0, Some(places([PLACES, 0]))), gone(300), here(600, Some(places([PLACES, PLACES])))];
    let played = play(&script, &noise(0, |_| 0.5), 2_000, wrong);
    let steepest = played.sliders.windows(2).map(|w| w[1][1] - w[0][1]).skip(5).fold(0.0, f32::max);
    // The panel counts whole thousandths of a second, so a block has 2 or 3 of them.
    check(steepest < 0.003_01, format!("one step of {steepest}"))?;
    check(played.sliders.last() == Some(&[1.0; 2]), "it never arrives")
}

/// The cable comes out again in the middle of the walk. A hand closes B, and nobody sees it.
fn nothing_gets_louder_by_itself(wrong: Wrong) -> Result<(), String> {
    let script = vec![
        here(0, Some(places([PLACES, 0]))),
        gone(300),
        here(600, Some(places([PLACES, PLACES]))),
        gone(900),
        here(1_800, Some(places([PLACES, 0]))),
    ];
    let played = play(&script, &noise(0, |_| 0.5), 2_000, wrong);
    let at = |ms: u64| played.sliders[(ms * RATE / 1_000) as usize / BLOCK][1];
    check(at(1_790) <= at(906), format!("from {} to {} while nobody saw the hand", at(906), at(1_790)))?;
    check(played.sliders.last() == Some(&[1.0, 0.0]), "it isn't closed")
}

/// Two runs with other hands on the headphones side.
fn the_headphones_side_never_changes_the_room(wrong: Wrong) -> Result<(), String> {
    let start = vec![here(0, Some(places([PLACES, 1_500]))), down(80, Key::Effect), up(120, Key::Effect)];
    let mut other = start.clone();
    for (i, ms) in (200..1_500).step_by(7).enumerate() {
        let place = (i * 997 % 4_096) as u16;
        other.push(moved(ms, if i % 2 == 0 { Knob::Phones } else { Knob::Blend }, place));
        if i % 9 == 0 {
            let key = if i % 2 == 0 { Key::CueA } else { Key::CueB };
            other.extend([down(ms, key), up(ms, key)]);
        }
    }
    let input = noise(u64::MAX / RATE, |_| 0.0);
    let (one, two) = (play(&start, &input, 2_000, wrong), play(&other, &input, 2_000, wrong));
    check(one.from(0, false).eq(two.from(0, false)), "the room differs")?;
    check(!one.from(300, true).eq(two.from(300, true)), "the headphones don't differ, so the test hears nothing")
}

fn a_press_that_is_told_twice_is_one(wrong: Wrong) -> Result<(), String> {
    let script = vec![here(0, Some(places([0; 2]))), down(100, Key::CueB)];
    let played = play(&script, &noise(0, |_| 0.5), 400, wrong);
    check(played.from(200, true).any(|x| x << 1 != 0), "Cue B isn't on")
}

type Check = fn(Wrong) -> Result<(), String>;

const CHECKS: [(Check, Wrong); 7] = [
    (silent_until_the_hands_are_known, Wrong::OpenAtStart),
    (closed_while_away_is_closed, Wrong::SlowClosing),
    (a_gap_changes_no_bit, Wrong::Forgets),
    (what_gets_louder_walks, Wrong::NoWalk),
    (nothing_gets_louder_by_itself, Wrong::WalksAlone),
    (the_headphones_side_never_changes_the_room, Wrong::PhonesInTheRoom),
    (a_press_that_is_told_twice_is_one, Wrong::TwoPresses),
];

#[test]
fn the_whole_way_keeps_its_rules() {
    for (check, _) in CHECKS {
        assert_eq!(check(Wrong::Nothing), Ok(()));
    }
}

#[test]
fn every_check_finds_its_fault() {
    for (check, wrong) in CHECKS {
        let found = check(wrong);
        println!("{wrong:?}: {found:?}");
        assert!(found.is_err(), "{wrong:?} wasn't found");
    }
}

/// Random hands on everything, cables that come out and converters that fall silent. At some moment B gets closed: by the
/// hand, while the cable is out, or while the converter is silent. From then on its slider only trembles at the bottom.
fn random_script(seed: u64) -> (Script, u64) {
    let mut random = Random::new(seed);
    let mut below = |n: u64| random.below(n as usize) as u64;
    let mut places = places([PLACES, PLACES]);
    let mut script = vec![here(0, Some(places))];
    let (close, how) = (300 + below(900), below(3));
    let (mut closed, mut seen, mut blind) = (None, true, false);
    for ms in 1..3_000 {
        if ms == close {
            places[usize::from(Knob::SliderB.number())] = 0;
            match how {
                0 if seen && !blind => {
                    script.push(moved(ms, Knob::SliderB, 0));
                    closed = Some(ms);
                }
                1 if seen && !blind => {
                    script.push((ms, News::Fault(Fault::NoKnobs)));
                    blind = true;
                }
                _ if seen => {
                    script.push(gone(ms));
                    seen = false;
                }
                _ => {}
            }
            continue;
        }
        let knob = Knob::ALL[below(16) as usize];
        if below(8) == 0 {
            let top = if knob == Knob::SliderB && ms > close { 190 } else { 4_096 };
            places[usize::from(knob.number())] = below(top) as u16;
            if seen && !blind {
                script.push(moved(ms, knob, places[usize::from(knob.number())]));
            }
        }
        if !seen {
            if below(150) == 0 {
                script.push(here(ms, Some(places)));
                (seen, blind) = (true, false);
                closed = closed.or((ms > close).then_some(ms));
            }
            continue;
        }
        if blind && below(150) == 0 {
            script.extend(Knob::ALL.into_iter().zip(places).map(|(knob, place)| moved(ms, knob, place)));
            blind = false;
            closed = closed.or((ms > close).then_some(ms));
        }
        match below(400) {
            0 => {
                script.push(gone(ms));
                seen = false;
            }
            1 if !blind => {
                script.push((ms, News::Fault(Fault::NoKnobs)));
                blind = true;
            }
            2..=9 => {
                let key = Key::ALL[below(6) as usize];
                script.extend([down(ms, key), up(ms + below(50), key)]);
            }
            10..=12 => {
                let choice = Choice { effect: 1 + below(3) as u8, channel: 1 + below(3) as u8 };
                script.push((ms, News::Chosen { choice, at: ms * 1_000 }));
            }
            13..=20 => script.push((ms, News::Turned { clicks: below(400) as i32 - 200, at: ms * 1_000 })),
            _ => {}
        }
    }
    script.sort_by_key(|(ms, _)| *ms);
    (script, closed.unwrap_or(2_900))
}

#[test]
fn random_hands_never_let_a_closed_channel_in() {
    std::thread::scope(|s| {
        for half in 0..2 {
            s.spawn(move || {
                for seed in (half..40).step_by(2) {
                    let (script, closed) = random_script(seed);
                    assert_eq!(twins(&script, closed, 3_000, Wrong::Nothing), Ok(()), "seed {seed}");
                }
            });
        }
    });
    let found = (0..40).filter(|seed| {
        let (script, closed) = random_script(*seed);
        twins(&script, closed, 3_000, Wrong::SlowClosing).is_err()
    });
    assert!(found.count() > 20, "a slider that closes slowly is found");
}

/// The panel may run in the callback of the card, so it takes no memory there.
#[test]
fn nothing_is_reserved_while_it_runs() {
    let (script, _) = random_script(3);
    let mut panel = Panel::new(Marks::default());
    let mut count = 0;
    // It panics when memory is reserved or freed.
    deck_bench::guard::forbid(|| {
        for (ms, news) in &script {
            panel.news(news, ms * 1_000, &mut |_, _| count += 1);
            std::hint::black_box((panel.says(), panel.orders([0.5; 6], 1)));
        }
    });
    assert!(count > 1_000);
}
