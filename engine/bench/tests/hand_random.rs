//! Random hands together with random presses, repeatable from a number. The real deck must do the same as the reference
//! deck of `tests/hand_reference`: the same sound, the same status at the end of each block, and every old track given back
//! once. It must also give the same sound at every block size, bit for bit.
//!
//! There are three families of scripts:
//!
//! - `Whole`: cards where all times of the hand are whole output frames, and files at the same rate;
//! - `Uneven`: other cards, and files at other rates;
//! - `Growing`: tracks that are still being decoded while they play.
//!
//! A script is skipped when the rules leave its answer open, or when it hangs on the last digit of a fraction. The test
//! counts them, and stops when they are more than one in eight.
//!
//! When a script fails, the test makes it shorter as long as it still fails, and prints the number and what is left.
//!
//! - `DECK_SCRIPTS=20000` plays that many scripts of each family.
//! - `DECK_SEED=1234` plays only that one.

mod hand_reference;

use deck_bench::measure;
use deck_bench::run::{Blocks, Script, run};
use deck_core::{CHUNK, Deck, Hand, Press, Wheel};
use hand_reference::compare::{Plan, PressPlan, TrackPlan, What, difference, record};
use hand_reference::tools::{Make, R, engine, load, reference, soft_low_notes};
use hand_reference::{HandDeck, Mistake, Place};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Scripts of each family in a normal run.
const SCRIPTS: [(Family, u64); 3] = [(Family::Whole, 300), (Family::Uneven, 60), (Family::Growing, 120)];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Whole,
    Uneven,
    Growing,
}

/// Numbers that look random and are always the same for the same seed.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, end: u64) -> u64 {
        self.next() % end.max(1)
    }

    /// True `times` times out of 100.
    fn chance(&mut self, times: u64) -> bool {
        self.below(100) < times
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len() as u64) as usize]
    }

    /// Between two numbers.
    fn between(&mut self, from: f64, to: f64) -> f64 {
        from + (to - from) * self.below(1 << 30) as f64 / (1u64 << 30) as f64
    }
}

/// How a hand moves during one touch: how far it is after `t` seconds, in seconds of music.
fn movement(dice: &mut Dice) -> Box<dyn FnMut(f64) -> f64> {
    let way = if dice.chance(50) { 1.0 } else { -1.0 };
    match dice.below(7) {
        0 => Box::new(|_| 0.0),
        1 => {
            let speed = way * dice.between(0.01, 1.5);
            Box::new(move |t| speed * t)
        }
        // Up to beyond the speed at which it is silent.
        2 => {
            let speed = way * dice.between(1.5, 20.0);
            Box::new(move |t| speed * t)
        }
        3 | 4 => {
            let (wide, often) = (way * dice.between(0.002, 0.06), dice.between(2.0, 12.0));
            Box::new(move |t| wide * (1.0 - (std::f64::consts::TAU * often * t).cos()))
        }
        // It trembles.
        5 => {
            let mut own = Dice(dice.next());
            Box::new(move |_| own.between(-0.0004, 0.0004))
        }
        // It stands, and then it is suddenly somewhere else.
        _ => {
            let (when, far) = (dice.between(0.0, 0.1), way * dice.between(0.0, 1.0));
            Box::new(move |t| if t < when { 0.0 } else { far })
        }
    }
}

fn random_plan(seed: u64, family: Family) -> Plan {
    let mut dice = Dice(seed.wrapping_mul(0x2545_f491_4f6c_dd1d) ^ family as u64);
    let rate = match family {
        // A slow card makes more happen in fewer frames.
        Family::Whole => dice.pick(&[8000, 8000, 8000, 16_000, 48_000]),
        Family::Uneven => dice.pick(&[44_100, 22_050, 48_000]),
        Family::Growing => 48_000,
    };
    let ms = |ms: f64| (ms * f64::from(rate) / 1000.0) as u64;
    let wheel = dice.pick(&[Wheel::TRACKPAD, Wheel::TRACKPAD, Wheel::JOG]);

    // First the hands.
    let mut hands: Vec<Hand> = Vec::new();
    let mut at = ms(dice.between(0.0, 60.0));
    let mut touch = 0;
    for _ in 0..1 + dice.below(5) {
        touch += 1 + dice.below(2);
        let begins = at;
        let ends = begins + ms(if dice.chance(25) { dice.between(0.0, 12.0) } else { dice.between(5.0, 180.0) });
        let mut moves = movement(&mut dice);
        let steady = dice.chance(60);
        let mut gone = 0.0;
        while at <= ends {
            gone = moves((at - begins) as f64 / f64::from(rate));
            // No more digits than a sum of many touches can hold. How long a deck rests must not hang on a rounding here.
            // `hand_edges.rs` has a test for it.
            gone = (gone * f64::from(1 << 20)).round() / f64::from(1 << 20);
            // Some are lost, also the first one of a touch.
            if hands.is_empty() || !dice.chance(6) {
                hands.push(Hand { touch, at, gone, on: true });
            }
            if dice.chance(3)
                && let Some(last) = hands.last().copied()
            {
                hands.push(last);
            }
            let usual = wheel.gap * 0.7;
            at += ms(if steady { usual } else { dice.between(0.0, 3.0 * wheel.gap) }).max(1);
        }
        at = ends;
        // Without its release, the next touch ends it.
        // A release alone, whose touch was lost, has its own test in `hand_rules.rs`.
        let seen = hands.iter().any(|hand| hand.touch == touch);
        if seen && !dice.chance(12) {
            // Some let go while they move, and some at the place of their last report.
            if dice.chance(50) {
                gone = moves((at - begins) as f64 / f64::from(rate));
                gone = (gone * f64::from(1 << 20)).round() / f64::from(1 << 20);
            }
            hands.push(Hand { touch, at, gone, on: false });
            if dice.chance(15) {
                // An old release that comes late.
                hands.push(Hand { touch, at: at + ms(dice.between(0.0, 60.0)), gone, on: dice.chance(30) });
            }
        }
        at += match dice.below(4) {
            0 => 0,
            1 => ms(dice.between(0.0, 12.0)),
            2 => ms(dice.between(0.0, 30.0)),
            _ => ms(dice.between(20.0, 200.0)),
        };
    }
    hands.sort_by_key(|hand| hand.at);
    let end = at + ms(dice.between(40.0, 120.0));

    // Then the buttons, often at the same moment as the hand or near it.
    let mut presses = vec![PressPlan { what: What::Load(0), at: 0, heard: 0 }];
    let mut loads = 1;
    if dice.chance(20) {
        presses.push(PressPlan { what: What::Quantize(true), at: 0, heard: 0 });
    }
    if dice.chance(75) {
        presses.push(PressPlan { what: What::Play, at: 0, heard: 0 });
    }
    let mut moments: Vec<u64> = (0..dice.below(9))
        .map(|_| {
            let near = hands[dice.below(hands.len() as u64) as usize].at;
            match dice.below(4) {
                0 => near,
                1 => near + dice.below(ms(12.0)),
                2 => near.saturating_sub(dice.below(ms(12.0))),
                _ => dice.below(end),
            }
        })
        .collect();
    moments.sort_unstable();
    let mut held = false;
    for at in moments {
        let what = match dice.below(100) {
            _ if held && dice.chance(45) => What::CueUp,
            0..38 => What::Play,
            38..62 if !held => What::CueDown,
            62..88 => What::Tempo(dice.pick(&[0.0, 0.04, -0.08, 0.16, -0.16, 0.013, 9.0, f64::NAN])),
            88..91 => What::KeyLock(dice.chance(50)),
            91..95 => What::Quantize(dice.chance(50)),
            95..100 => {
                loads += 1;
                What::Load(loads - 1)
            }
            _ => What::Play,
        };
        held = what == What::CueDown || (held && what != What::CueUp);
        let delay = if dice.chance(50) { 0 } else { dice.below(ms(40.0)) };
        presses.push(PressPlan { what, at, heard: at.saturating_sub(delay) });
    }
    let tracks = (0..loads).map(|i| random_track(&mut dice, family, rate, i, end)).collect();
    Plan { rate, wheel, tracks, presses, hands, frames: end }
}

fn random_track(dice: &mut Dice, family: Family, card: u32, i: usize, end: u64) -> TrackPlan {
    let rate = if family == Family::Uneven { dice.pick(&[44_100, 48_000, 22_050]) } else { card };
    let long = dice.pick(&[0.06, 0.15, 0.4, 1.0, 1.5]);
    let mut frames = (long * f64::from(rate)) as usize + 11;
    let mut grows = Vec::new();
    if family == Family::Growing {
        frames = dice.pick(&[CHUNK + 5000, 3 * CHUNK, 60_011]);
        let mut at = 0;
        let mut ready = dice.pick(&[0, CHUNK, CHUNK]);
        loop {
            grows.push((at, ready));
            if ready >= frames {
                break;
            }
            // Sometimes the decoder is late for the whole script.
            at += dice.below(end / 2);
            ready += CHUNK;
        }
    }
    let gap = f64::from(rate) * dice.between(0.02, 0.2);
    let beats = (0..100).map(|beat| beat as f64 * gap + 7.3).take_while(|place| *place < frames as f64).collect();
    TrackPlan { rate, frames, skip: 1000 * i, beats, grows }
}

/// What is wrong with a deck in a plan, or `None`. It stops at a panic too.
fn fault(plan: &Plan, make: &dyn Fn(u32) -> Box<dyn Deck>, block: usize) -> Option<String> {
    let played = catch_unwind(AssertUnwindSafe(|| difference(plan, make, block)));
    match played {
        Ok((wanted, found)) => found.filter(|_| wanted.deck.unsure().is_none()),
        Err(why) => {
            let why =
                why.downcast_ref::<String>().cloned().or_else(|| why.downcast_ref::<&str>().map(|s| s.to_string()));
            Some(format!("it stopped: {}", why.unwrap_or_default()))
        }
    }
}

/// Makes a plan shorter as long as it still fails.
fn smallest(mut plan: Plan, fails: &dyn Fn(&Plan) -> bool) -> Plan {
    // Not down to a release alone, which is another question.
    let whole = |plan: &Plan| {
        let seen = |i: usize| plan.hands[..i].iter().any(|before| before.touch == plan.hands[i].touch);
        (0..plan.hands.len()).all(|i| plan.hands[i].on || seen(i))
    };
    let fails = |plan: &Plan| whole(plan) && fails(plan);
    loop {
        let before = plan.clone();
        for i in (0..plan.hands.len()).rev() {
            let mut less = plan.clone();
            less.hands.remove(i);
            if fails(&less) {
                plan = less;
            }
        }
        for i in (1..plan.presses.len()).rev() {
            let mut less = plan.clone();
            less.presses.remove(i);
            if fails(&less) {
                plan = less;
            }
        }
        for frames in [plan.frames / 2, plan.frames * 3 / 4, plan.frames * 19 / 20] {
            let less = Plan { frames, ..plan.clone() };
            if fails(&less) {
                plan = less;
                break;
            }
        }
        if plan == before {
            return plan;
        }
    }
}

fn number(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.parse().ok()
}

fn seeds(count: u64) -> std::ops::Range<u64> {
    match number("DECK_SEED") {
        Some(seed) => seed..seed + 1,
        None => 0..number("DECK_SCRIPTS").unwrap_or(count),
    }
}

/// Runs a family on four threads, and says how often each place was reached.
fn plays_like_the_reference(family: Family, make: fn(u32) -> Box<dyn Deck>) -> HashMap<Place, u64> {
    let count = SCRIPTS.iter().find(|one| one.0 == family).map_or(0, |one| one.1);
    let seeds = seeds(count);
    let all = seeds.end - seeds.start;
    let work = |part: u64| {
        let (mut unsure, mut reached) = (0, HashMap::new());
        for seed in seeds.clone().filter(|seed| seed % 4 == part) {
            let plan = random_plan(seed, family);
            let block = [1, 64, 127, 512][(seed / 4 % 4) as usize];
            let (wanted, found) = match catch_unwind(AssertUnwindSafe(|| difference(&plan, &make, block))) {
                Ok(played) => played,
                Err(_) => panic!("script {seed} of {family:?} stopped the deck:\n{plan:#?}"),
            };
            if let Some(why) = wanted.deck.unsure() {
                *unsure_reasons(&mut reached, why) += 1;
                unsure += 1;
                continue;
            }
            for place in wanted.reached() {
                *reached.entry(Err(place)).or_insert(0) += 1;
            }
            if found.is_some() {
                let small = smallest(plan, &|plan| fault(plan, &make, block).is_some());
                let what = fault(&small, &make, block).unwrap_or_default();
                panic!("script {seed} of {family:?}, in blocks of {block}: {what}\n{small:#?}");
            }
        }
        (unsure, reached)
    };
    let mut total = HashMap::new();
    let mut unsure = 0;
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4).map(|part| scope.spawn(move || work(part))).collect();
        for thread in threads {
            let (more, reached) = thread.join().unwrap_or_else(|why| std::panic::resume_unwind(why));
            unsure += more;
            for (what, times) in reached {
                *total.entry(what).or_insert(0) += times;
            }
        }
    });
    let reasons: Vec<_> = total.iter().filter_map(|(what, times)| what.ok().map(|why| (why, times))).collect();
    println!("{family:?}: {unsure} of {all} scripts are open: {reasons:?}");
    assert!(all < 8 || unsure * 8 <= all, "{unsure} of {all} scripts of {family:?} are open: {reasons:?}");
    total.into_iter().filter_map(|(what, times)| what.err().map(|place| (place, times))).collect()
}

type Counted = HashMap<Result<&'static str, Place>, u64>;

fn unsure_reasons<'a>(counted: &'a mut Counted, why: &'static str) -> &'a mut u64 {
    counted.entry(Ok(why)).or_insert(0)
}

#[test]
fn the_real_deck_plays_like_the_reference() {
    plays_like_the_reference(Family::Whole, engine);
}

#[test]
fn the_real_deck_plays_like_the_reference_on_other_cards() {
    plays_like_the_reference(Family::Uneven, engine);
}

#[test]
fn the_real_deck_plays_like_the_reference_while_the_track_is_decoded() {
    plays_like_the_reference(Family::Growing, engine);
}

/// The reference deck against itself: the scripts are sound, and they come to all the difficult places.
#[test]
fn the_scripts_reach_every_difficult_place() {
    let mut total: HashMap<Place, u64> = HashMap::new();
    for (family, _) in SCRIPTS {
        for (place, times) in plays_like_the_reference(family, reference) {
            *total.entry(place).or_insert(0) += times;
        }
    }
    println!("{total:?}");
    if number("DECK_SEED").is_none() {
        for place in Place::ALL {
            let times = total.get(&place).copied().unwrap_or(0);
            assert!(times >= 3, "only {times} scripts reach {place:?}");
        }
    }
}

#[test]
fn every_block_size_gives_the_same_sound() {
    for seed in seeds(60) {
        let plan = random_plan(seed, if seed % 3 == 0 { Family::Uneven } else { Family::Whole });
        let right = record(&plan, &engine, &Blocks::Same(256));
        for blocks in [Blocks::Same(1), Blocks::Same(127), Blocks::Cycle(vec![0, 512, 3, 64])] {
            let other = record(&plan, &engine, &blocks);
            if right.sound != other.sound {
                let differs = |plan: &Plan| {
                    let [one, two] = [&Blocks::Same(256), &blocks].map(|blocks| record(plan, &engine, blocks).sound);
                    measure::first_difference(&one, &two, 0.0)
                };
                let small = smallest(plan, &|plan| differs(plan).is_some());
                panic!("script {seed} differs with {blocks:?} at output frame {:?}:\n{small:#?}", differs(&small));
            }
            let end = |recording: &deck_bench::run::Recording| recording.blocks.last().map(|block| block.status);
            assert_eq!(end(&right), end(&other), "script {seed} ends in another way with {blocks:?}");
        }
    }
}

on_both_hand_decks! {
    a_hand_that_moves_like_a_real_one_never_clicks,
}

/// Scratches like a person does them: up to 6 turns a second and twice the normal speed, and at rest when they let go.
fn a_hand_that_moves_like_a_real_one_never_clicks(make: Make) {
    // By the rules, a wheel stays below -90 dB. A trackpad comes to -75.7 dB, 6 ms after a hand lets go that has just
    // stopped: the deck starts again while the end of the movement is still heard.
    let most = |wheel| if wheel == Wheel::JOG { -80.0 } else { -75.0 };
    let track = soft_low_notes(R, 200_000, 0);
    for seed in 0..12 {
        let mut dice = Dice(seed);
        let wheel = if seed % 2 == 0 { Wheel::TRACKPAD } else { Wheel::JOG };
        let mut script = Script::new(110_000).on_wheel(wheel).press(0, load(R, &track));
        if dice.chance(70) {
            script = script.press(0, Press::Play);
        }
        let mut at = 30_000;
        for touch in 1..=3 {
            // Two movements on top of each other, which begin and end softly.
            let turns = [dice.between(1.0, 6.0), dice.between(0.5, 3.0)];
            let wide = turns.map(|turns| dice.between(0.2, 1.0) / (std::f64::consts::TAU * turns));
            let lasts = 9600 + dice.below(9600);
            let gone = |k: u64| {
                let t = k as f64 / f64::from(R);
                let edge = |k: u64| deck_core::soft(k as f64 / 4800.0);
                let sum: f64 = (0..2).map(|i| wide[i] * (std::f64::consts::TAU * turns[i] * t).sin()).sum();
                sum * edge(k) * edge(lasts - k)
            };
            let mut k = 0;
            while k < lasts {
                script = script.hand(at + k, touch, gone(k));
                k += if wheel == Wheel::JOG { 48 } else { 384 + dice.below(190) };
            }
            script = script.release(at + lasts, touch, gone(lasts));
            at += lasts + dice.below(9600);
        }
        let sound = run(&mut *make(R), &script, &Blocks::Same(256)).sound;
        let click = measure::click(&sound[28_000..], R);
        assert!(click.db < most(wheel), "hand {seed}: {:.1} dB at output frame {}", click.db, 28_000 + click.frame);
    }
}

#[test]
fn every_planted_mistake_is_caught() {
    for mistake in Mistake::ALL {
        let caught = (0..200).find(|seed| {
            let plan = random_plan(*seed, Family::Whole);
            fault(&plan, &move |rate| Box::new(HandDeck::with(rate, mistake)), 64).is_some()
        });
        println!("{mistake:?} is caught by script {caught:?}");
        assert!(caught.is_some(), "no script catches {mistake:?}");
    }
}
