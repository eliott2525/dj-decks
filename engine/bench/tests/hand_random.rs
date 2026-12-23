//! Random hands together with random presses, repeatable from a number. The real deck must do the same as the reference
//! deck of `tests/hand_reference`: the same sound, the same status at the end of each block, and every old track given back
//! once. It must also give the same sound at every block size, bit for bit.
//!
//! There are five families of scripts:
//!
//! - `Whole`: cards where all times of the hand are whole output frames, and files at the same rate;
//! - `Uneven`: other cards, and files at other rates;
//! - `Growing`: tracks that are still being decoded while they play. In most of them, the hand runs into the part that isn't
//!   decoded, and the decoder catches up or the hand lets go near that moment;
//! - `Locked`: key lock with our own grain machine, and hands and new tracks near the moments at which its blends begin;
//! - `Card`: another sound card while presses and reports still wait. Only where the deck ends up is compared.
//!
//! A script is skipped when the rules leave its answer open, or when it hangs on the last digit of a fraction. The test
//! counts them, and stops when they are more than one in seven.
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
use hand_reference::tools::{Make, R, engine, engine_that_locks, load, reference, soft_low_notes};
use hand_reference::{HandDeck, Mistake, Place};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Scripts of each family in a normal run.
const SCRIPTS: [(Family, u64); 5] =
    [(Family::Whole, 400), (Family::Uneven, 60), (Family::Growing, 200), (Family::Locked, 80), (Family::Card, 300)];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Whole,
    Uneven,
    Growing,
    Locked,
    Card,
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
        Family::Whole | Family::Card => dice.pick(&[8000, 8000, 8000, 16_000, 48_000]),
        Family::Uneven => dice.pick(&[44_100, 22_050, 48_000]),
        Family::Growing | Family::Locked => 48_000,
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
    if family == Family::Locked {
        presses.push(PressPlan { what: What::KeyLock(dice.chance(70)), at: 0, heard: 0 });
        presses.push(PressPlan { what: What::Tempo(dice.pick(&[0.0, 0.06, -0.08, 0.16])), at: 0, heard: 0 });
    }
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
            0..34 => What::Play,
            34..58 if !held => What::CueDown,
            58..64 => What::LoopIn,
            64..88 => What::Tempo(dice.pick(&[0.0, 0.04, -0.08, 0.16, -0.16, 0.013, 9.0, f64::NAN])),
            _ if family == Family::Locked && dice.chance(40) => What::KeyLock(dice.chance(50)),
            88..90 => What::KeyLock(dice.chance(50)),
            90..93 => What::Quantize(dice.chance(50)),
            93..96 => What::LoopIn,
            96 => What::LoopExit,
            97..100 => {
                loads += 1;
                What::Load(loads - 1)
            }
            _ => What::Play,
        };
        held = what == What::CueDown || (held && what != What::CueUp);
        let delay = if dice.chance(50) { 0 } else { dice.below(ms(40.0)) };
        let mut heard = at.saturating_sub(delay);
        // Often in the 2 ms of a start.
        let start = presses.iter().rev().find(|press| matches!(press.what, What::Play | What::CueDown));
        if let Some(start) = start
            && at - start.at < ms(80.0)
            && dice.chance(40)
        {
            heard = (start.at + dice.below(ms(2.0) + 2)).min(at);
        }
        presses.push(PressPlan { what, at, heard });
    }
    let tracks = (0..loads).map(|i| random_track(&mut dice, family, rate, i, end)).collect();
    let mut plan =
        Plan { rate, wheel, tracks, presses, hands, frames: end, locks: family == Family::Locked, card: None };
    match family {
        Family::Whole if dice.chance(12) => around_a_start(&mut dice, &mut plan),
        Family::Whole if dice.chance(8) => after_the_end(&mut dice, &mut plan),
        Family::Growing if dice.chance(75) => into_the_edge(&mut dice, &mut plan),
        Family::Locked if dice.chance(75) => near_a_blend(&mut dice, &mut plan),
        Family::Card => another_card(&mut dice, &mut plan),
        _ => {}
    }
    plan
}

/// A deck that is paused inside the track starts, a hand comes during the 2 ms or soon after them, and a press comes whose
/// `heard` lies in those 2 ms.
fn around_a_start(dice: &mut Dice, plan: &mut Plan) {
    let ms = |ms: f64| (ms * f64::from(plan.rate) / 1000.0) as u64;
    let starts = ms(80.0) + dice.below(ms(10.0));
    let soon = if dice.chance(50) { 2.0 } else { 15.0 };
    let touches = starts + dice.below(ms(soon));
    let first = plan.hands[0].at;
    plan.hands.retain(|hand| hand.at < first + ms(200.0));
    plan.hands.iter_mut().for_each(|hand| hand.at = hand.at - first + touches);
    let now = |what: What, at: u64| PressPlan { what, at, heard: at };
    plan.presses = vec![now(What::Load(0), 0), now(What::Play, 0), now(What::Play, ms(50.0))];
    // It starts by Play, or by holding Cue at the cue point.
    let holds = dice.chance(40);
    if holds {
        plan.presses.push(now(What::CueDown, ms(65.0)));
        plan.presses.push(now(What::CueUp, ms(70.0)));
    }
    plan.presses.push(now(if holds { What::CueDown } else { What::Play }, starts));
    let mut at = touches;
    for _ in 0..1 + dice.below(3) {
        at += dice.below(ms(20.0));
        let what = if holds && dice.chance(50) {
            What::CueUp
        } else {
            dice.pick(&[What::Play, What::CueDown, What::CueDown, What::LoopIn])
        };
        plan.presses.push(PressPlan { what, at, heard: (starts + dice.below(ms(2.0) + 3)).min(at) });
    }
    plan.tracks[0] = TrackPlan { frames: ms(400.0) as usize, ..plan.tracks[0].clone() };
    plan.frames = ms(400.0);
}

/// The hand pushes a paused deck past the end and lets go. The buttons come while the last movement still sounds.
fn after_the_end(dice: &mut Dice, plan: &mut Plan) {
    let ms = |ms: f64| (ms * f64::from(plan.rate) / 1000.0) as u64;
    let lets_go = ms(30.0) + dice.below(ms(30.0));
    let gone = dice.between(0.11, 0.2);
    let hand = |at: u64, gone: f64, on: bool| Hand { touch: 1, at, gone, on };
    plan.hands = vec![hand(ms(10.0), 0.0, true), hand(ms(30.0), gone, true), hand(lets_go, gone, false)];
    plan.presses = vec![PressPlan { what: What::Load(0), at: 0, heard: 0 }];
    for _ in 0..1 + dice.below(3) {
        let at = plan.presses[plan.presses.len() - 1].at.max(lets_go) + dice.below(ms(15.0));
        let what = dice.pick(&[What::Play, What::Play, What::CueDown, What::LoopIn]);
        plan.presses.push(PressPlan { what, at, heard: at - dice.below(ms(10.0)) });
    }
    plan.tracks[0] = TrackPlan { frames: ms(100.0) as usize, ..plan.tracks[0].clone() };
    plan.frames = ms(200.0);
}

/// The first hand moves steadily into the part that isn't decoded. The decoder catches up near that moment, or the hand
/// lets go, or both.
fn into_the_edge(dice: &mut Dice, plan: &mut Plan) {
    let touches = 1000 + dice.below(6000);
    let plays = plan.presses.iter().any(|press| press.what == What::Play && press.at == 0);
    let begins = if plays { touches as f64 } else { 0.0 };
    let speed = if dice.chance(70) { dice.between(2.0, 8.0) } else { dice.between(0.2, 2.0) };
    let arrives = touches + ((CHUNK as f64 - begins) / speed) as u64 + 1000;
    let near = |dice: &mut Dice| arrives - 900 + dice.below(1500);
    // On a playing deck, the track often comes to rest in the middle of the fall or just after it. Until then the deck plays
    // on by itself. After a hand that lets go while it moves, that takes `gap` and 20 ms, and the way of the hand gets longer.
    // The part of its own speed that comes back late (rule 59) makes the deck go less far.
    let rests = plays && dice.chance(50);
    let stands = dice.chance(50) || rests && plan.wheel == Wheel::JOG;
    let (gap, smooth) = (48.0 * plan.wheel.gap, 48.0 * plan.wheel.smooth);
    let own = if stands {
        f64::max(480.0, gap + smooth - 900.0)
    } else {
        gap + 960.0 - speed.min(1.0) * (gap + 240.0) + (960.0 - smooth) / 2.0 * speed
    };
    // Nobody presses a button before that. Else the track is often elsewhere.
    plan.presses.retain(|press| press.at == 0 || press.at > arrives - 900);
    let ends = if rests {
        touches + ((CHUNK as f64 - begins - own - dice.between(-300.0, 480.0)) / speed) as u64
    } else if dice.chance(60) {
        near(dice)
    } else {
        arrives + 3000
    };
    let mut hands: Vec<Hand> = (touches..ends)
        .step_by((plan.wheel.gap * 36.0) as usize)
        .map(|at| Hand { touch: 1, at, gone: speed * (at - touches) as f64 / 48_000.0, on: true })
        .collect();
    let gone = speed * (ends - touches) as f64 / 48_000.0;
    if stands {
        // It stands for a moment, in the middle of the fall or after it.
        hands.push(Hand { touch: 1, at: ends, gone, on: true });
        hands.push(Hand { touch: 1, at: ends + 900, gone, on: false });
    } else {
        hands.push(Hand { touch: 1, at: ends, gone, on: false });
    }
    let last = hands[hands.len() - 1].at;
    // The other hands come after it, as they were.
    let first = plan.hands.iter().map(|hand| hand.touch).min().unwrap_or(1);
    let begins = plan.hands.iter().find(|hand| hand.touch > first).map_or(0, |hand| hand.at);
    let later = (last + dice.below(3000)).saturating_sub(begins);
    hands.extend(plan.hands.iter().filter(|hand| hand.touch > first).map(|hand| Hand { at: hand.at + later, ..*hand }));
    hands.sort_by_key(|hand| hand.at);
    plan.hands = hands;
    let grows = if rests { last + gap as u64 + 960 + dice.below(6000) } else { near(dice) };
    plan.tracks[0] = TrackPlan { grows: vec![(0, CHUNK), (grows, 60_011)], frames: 60_011, ..plan.tracks[0].clone() };
    plan.frames = plan.frames.max(plan.hands[plan.hands.len() - 1].at + 4000);
}

/// The hands and one press come soon after a moment at which key lock changes the sound: a start, the switch, or the end
/// of a hand. The blend begins up to 60 ms later, so all of that time counts.
fn near_a_blend(dice: &mut Dice, plan: &mut Plan) {
    let begins = 200 + dice.below(4000);
    let speed = dice.pick(&[0.06, -0.08, 0.16]);
    let on = dice.below(3);
    let now = |what: What, at: u64| PressPlan { what, at, heard: at };
    plan.presses = vec![
        now(What::Load(0), 0),
        now(What::Tempo(speed), 0),
        now(What::KeyLock(on != 1), 0),
        now(What::Play, begins),
    ];
    // After the start itself, after switching it on, or after switching it off.
    let changes = begins + if on == 0 { 0 } else { 4000 + dice.below(1000) };
    if on > 0 {
        plan.presses.push(now(What::KeyLock(on == 1), changes));
    }
    let span = if on == 2 { 600 } else { 3800 };
    let mut at = changes + dice.below(span);
    if dice.chance(30) {
        plan.tracks.push(TrackPlan { skip: 5000, ..plan.tracks[0].clone() });
        plan.presses.push(now(What::Load(plan.tracks.len() - 1), at));
        plan.presses.push(now(What::Play, at + 1500));
        at += 1500 + dice.below(3800);
    }
    plan.tracks[0] = TrackPlan { frames: 60_011, ..plan.tracks[0].clone() };
    plan.hands.clear();
    for touch in 1..=3 {
        let held = if dice.chance(50) { dice.below(600) } else { 900 + dice.below(4000) };
        let gone = dice.between(-0.02, 0.02);
        plan.hands.push(Hand { touch, at, gone: 0.0, on: true });
        plan.hands.push(Hand { touch, at: at + held, gone, on: false });
        // The next one often comes in the blend that follows the end of this one.
        at += held + dice.below(6000);
    }
    plan.frames = at + 5000;
}

/// The card changes near a report of the hand. What comes in the 40 ms after that waits, and nothing comes later.
fn another_card(dice: &mut Dice, plan: &mut Plan) {
    let ms = |ms: f64| (ms * f64::from(plan.rate) / 1000.0) as u64;
    let near = plan.hands[dice.below(plan.hands.len() as u64) as usize].at;
    let changes = near.saturating_sub(dice.below(ms(30.0))).max(1);
    let ends = changes + ms(40.0);
    plan.presses.retain(|press| press.at < ends);
    plan.hands.retain(|hand| hand.at < ends);
    for _ in 0..dice.below(4) {
        let hands: Vec<u64> = plan.hands.iter().map(|hand| hand.at).filter(|at| *at >= changes).collect();
        let at = if hands.is_empty() || dice.chance(40) { changes + dice.below(ms(40.0)) } else { dice.pick(&hands) };
        let what = match dice.below(6) {
            0 => What::Play,
            1 => What::CueDown,
            2 => What::CueUp,
            3 => What::LoopIn,
            4 => What::Tempo(dice.pick(&[0.0, 0.08, -0.16])),
            _ => {
                plan.tracks.push(TrackPlan { skip: 7000, ..plan.tracks[0].clone() });
                What::Load(plan.tracks.len() - 1)
            }
        };
        plan.presses.push(PressPlan { what, at, heard: at.saturating_sub(dice.below(ms(20.0))) });
    }
    plan.presses.sort_by_key(|press| press.at);
    plan.frames = changes;
    plan.card = Some(dice.pick(&[8000, 44_100, 48_000, 96_000]));
}

fn random_track(dice: &mut Dice, family: Family, card: u32, i: usize, end: u64) -> TrackPlan {
    let rate = if family == Family::Uneven { dice.pick(&[44_100, 48_000, 22_050]) } else { card };
    let long = dice.pick(&[0.0, 0.02, 0.06, 0.06, 0.15, 0.4, 0.4, 1.0, 1.0, 1.5, 1.5]);
    // Also one without a single frame.
    let mut frames = if long == 0.0 { 0 } else { (long * f64::from(rate)) as usize + 11 };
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

const STOPPED: &str = "it stopped:";

/// What is wrong with a deck in a plan, or `None`. It stops at a panic too.
fn fault(plan: &Plan, make: &dyn Fn(u32) -> Box<dyn Deck>, block: usize) -> Option<String> {
    let played = catch_unwind(AssertUnwindSafe(|| difference(plan, make, block)));
    match played {
        Ok((wanted, found)) => found.filter(|_| wanted.deck.unsure().is_none()),
        Err(why) => {
            let why =
                why.downcast_ref::<String>().cloned().or_else(|| why.downcast_ref::<&str>().map(|s| s.to_string()));
            Some(format!("{STOPPED} {}", why.unwrap_or_default()))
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
            // Before another card, the last frame decides what still waits.
            if plan.card.is_some() {
                break;
            }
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
    assert!(all < 8 || unsure * 7 <= all, "{unsure} of {all} scripts of {family:?} are open: {reasons:?}");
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

#[test]
fn the_real_deck_plays_like_the_reference_with_key_lock() {
    plays_like_the_reference(Family::Locked, engine_that_locks);
}

#[test]
fn the_real_deck_ends_up_like_the_reference_after_another_card() {
    plays_like_the_reference(Family::Card, engine);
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
        let rare: Vec<Place> =
            Place::ALL.into_iter().filter(|place| total.get(place).copied().unwrap_or(0) < 3).collect();
        assert!(rare.is_empty(), "less than 3 scripts reach {rare:?}");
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
    // A trackpad may be louder after a hand lets go that has just stopped: the deck starts again while the end of the
    // movement is still heard.
    let most = |wheel| if wheel == Wheel::JOG { -80.0 } else { -70.0 };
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
                k += if wheel == Wheel::JOG { 48 } else { 384 + dice.below(418) };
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
    let caught = |mistake: Mistake| {
        // The family that has the places where this mistake is heard.
        let family = match mistake {
            Mistake::ArrivesAtOnce | Mistake::LetGoIsLoud => Family::Growing,
            Mistake::PressesFirst => Family::Card,
            Mistake::LockedUnderHand => Family::Locked,
            _ => Family::Whole,
        };
        let wrong = move |rate| -> Box<dyn Deck> {
            let mut deck = HandDeck::with(rate, mistake);
            deck.locks = family == Family::Locked;
            Box::new(deck)
        };
        // A deck that stops isn't a mistake that was heard.
        let heard =
            |seed: &u64| fault(&random_plan(*seed, family), &wrong, 64).is_some_and(|why| !why.starts_with(STOPPED));
        let caught = (0..200).find(heard);
        println!("{mistake:?} is caught by script {caught:?} of {family:?}");
        caught.is_some()
    };
    let missed: Vec<Mistake> = std::thread::scope(|scope| {
        let work = |part: usize| Mistake::ALL.into_iter().skip(part).step_by(4).filter(|one| !caught(*one)).collect();
        let threads: Vec<_> = (0..4).map(|part| scope.spawn(move || -> Vec<Mistake> { work(part) })).collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap_or_else(|why| std::panic::resume_unwind(why)))
            .collect()
    });
    assert!(missed.is_empty(), "no script catches {missed:?}");
}
