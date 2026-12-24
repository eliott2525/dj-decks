//! Random beat jumps, automatic loops, loop sizes and nudges, mixed with all the older presses except the hand and slip.
//! Repeatable from a number. The real deck must do the same as the reference deck of `tests/jump_reference`: the same
//! sound, the same status at the end of each block, and every old track given back once. It must also give the same sound
//! at every block size, bit for bit. The bench stops it when it reserves or frees memory while it plays.
//!
//! There are four families of scripts:
//!
//! - `Whole`: files at the rate of the card, with steady and uneven beats;
//! - `Nudged`: the same with turns of the edge of the wheel;
//! - `Uneven`: files at other rates, and cards that change. Here only the status is compared, because other tests judge
//!   how a file at another rate sounds;
//! - `Locked`: the real key lock. Again only the status: key lock must not move anything (rule 48).
//!
//! A script is skipped when the rules leave its answer open, or when it hangs on the last digit of a fraction. The test
//! counts them, and fails when they are too many. It also counts how often each interesting place was reached.
//!
//! When a script fails, the test makes it shorter as long as it still fails, and prints the number and what is left.
//!
//! - `DECK_SCRIPTS=20000` plays that many scripts of each family.
//! - `DECK_SEED=1234` plays only that one.

mod jump_reference;

use deck_bench::run::Blocks;
use deck_core::{Deck, Nudge, Wheel};
use jump_reference::compare::{
    Plan, PressPlan, Sounds, TrackPlan, What, fault, record, smallest, status_fault, wanted,
};
use jump_reference::tools::{Dice, Make, engine, reference, with_key_lock};
use jump_reference::{Event, Mistake, Reference};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// Scripts of each family in a normal run.
const SCRIPTS: [(Family, u64); 4] =
    [(Family::Whole, 300), (Family::Nudged, 80), (Family::Uneven, 80), (Family::Locked, 30)];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Whole,
    Nudged,
    Uneven,
    Locked,
}

fn beats(dice: &mut Dice, rate: u32, frames: usize) -> Vec<f64> {
    let second = f64::from(rate);
    let kind = dice.below(20);
    let gap = match kind {
        // Whole numbers, so that the last digit never decides.
        0..=6 => (second * dice.between(0.08, 0.35) / 16.0).round() * 16.0,
        // A gap with a simple fraction, and one of any kind.
        7..=9 => (second * dice.between(0.08, 0.35) * 8.0).round() / 8.0,
        _ => second * dice.between(0.08, 0.35),
    };
    match kind {
        // Too few to count with.
        18 => return Vec::new(),
        19 => return vec![second * 0.2],
        _ => {}
    }
    // The list can begin late, and end long before the track.
    let mut at = if dice.chance(80) { 0.0 } else { (gap * dice.between(0.0, 4.0)).round() };
    let end = if dice.chance(85) { frames as f64 } else { frames as f64 * dice.between(0.3, 1.0) };
    let loose = if kind >= 13 { dice.pick(&[0.02, 0.1, 0.5]) } else { 0.0 };
    let mut list = Vec::new();
    while at <= end && list.len() < 200 {
        list.push(at);
        at += gap * (1.0 + loose * dice.between(-1.0, 1.0));
    }
    list
}

fn size(dice: &mut Dice) -> f64 {
    let usual =
        [1.0 / 32.0, 1.0 / 16.0, 0.125, 0.25, 0.25, 0.5, 0.5, 0.5, 1.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 4.0, 4.0, 8.0];
    if dice.chance(88) {
        dice.pick(&usual)
    } else {
        dice.pick(&[0.75, 1.5, 3.0, 5.0, 16.0, 64.0, 65.0, 0.01, 0.0, f64::NAN])
    }
}

fn what(dice: &mut Dice, tracks: usize) -> What {
    // Simple fractions, so that the speed is an exact number.
    let small = |dice: &mut Dice| f64::from(dice.below(41) as u32) / 128.0 - 20.0 / 128.0;
    match dice.below(100) {
        0..=21 => What::Jump(size(dice) * if dice.chance(50) { 1.0 } else { -1.0 }),
        22..=36 => What::LoopBeats(size(dice)),
        37..=48 => What::LoopHalve,
        49..=57 => What::LoopDouble,
        58..=63 => What::LoopExit,
        64..=67 => What::LoopIn,
        68..=72 => What::LoopOut,
        73..=80 => What::Play,
        81..=83 => What::CueDown,
        84..=86 => What::CueUp,
        87..=88 => What::Quantize(dice.chance(70)),
        89..=91 => What::Tempo(if dice.chance(40) { 0.0 } else { small(dice) }),
        92..=96 => What::Bend(if dice.chance(45) { 0.0 } else { small(dice) }),
        97 => What::KeyLock(dice.chance(50)),
        _ => What::Load(dice.below(tracks as u64) as usize),
    }
}

/// Turns of the edge: slow, fast, and faster than the limit.
fn turns(dice: &mut Dice, rate: u32, frames: u64) -> Vec<Nudge> {
    let ms = |ms: f64| (ms * f64::from(rate) / 1000.0) as u64;
    let (mut all, mut gone) = (Vec::new(), 0.0);
    let mut at = ms(dice.between(5.0, 300.0));
    for _ in 0..1 + dice.below(5) {
        let lasts = ms(dice.between(10.0, 400.0)).max(1);
        let speed = dice.pick(&[0.01, 0.05, 0.2, 0.45, 0.9]) * if dice.chance(50) { 1.0 } else { -1.0 };
        let way = speed * lasts as f64 / f64::from(rate);
        let steady = dice.chance(60);
        let mut k = 0;
        while k <= lasts && at + k < frames {
            let t = k as f64 / lasts as f64;
            // A few reports are lost.
            if !dice.chance(4) {
                all.push(Nudge { at: at + k, gone: gone + way * t * t * (3.0 - 2.0 * t) });
            }
            k += if steady { ms(1.0) } else { ms(dice.between(0.3, 3.0)).max(1) };
        }
        gone += way;
        at += lasts + ms(dice.between(5.0, 400.0));
    }
    all
}

fn random_plan(seed: u64, family: Family) -> Plan {
    let mut dice = Dice(seed.wrapping_mul(0x2545_f491_4f6c_dd1d) ^ family as u64);
    let rate = match family {
        // A slow card makes more happen in fewer frames.
        Family::Whole | Family::Nudged => dice.pick(&[8000, 8000, 8000, 8000, 16_000, 48_000]),
        Family::Uneven => dice.pick(&[8000, 11_025, 22_050]),
        Family::Locked => 44_100,
    };
    let ms = |ms: f64| (ms * f64::from(rate) / 1000.0) as u64;
    let frames = ms(dice.between(500.0, if rate > 20_000 { 1200.0 } else { 2500.0 }));
    let mut tracks = Vec::new();
    for i in 0..1 + dice.below(2) as usize {
        let file = if family == Family::Uneven { dice.pick(&[8000, 12_000, 16_000, 22_050]) } else { rate };
        let count = (f64::from(file) * dice.between(0.5, 5.0)) as usize;
        let beats = beats(&mut dice, file, count);
        tracks.push(TrackPlan { rate: file, frames: count, skip: i * 5000, beats });
    }
    let press = |at, what| PressPlan { what, at, heard: at };
    let mut presses = vec![press(0, What::Load(0)), press(0, What::Quantize(dice.chance(65)))];
    if family == Family::Locked {
        presses.push(press(0, What::KeyLock(true)));
        presses.push(press(0, What::Tempo(dice.pick(&[0.0, 0.0625, -0.03125]))));
    } else if dice.chance(25) {
        presses.push(press(0, What::Tempo(dice.pick(&[0.0625, -0.03125, 0.125]))));
    }
    if dice.chance(20) {
        // Starts somewhere in the track.
        presses.push(press(0, What::Jump(dice.pick(&[1.0, 2.0, 4.0]))));
    }
    presses.push(press(0, What::Play));
    let mut at = ms(dice.between(0.0, 250.0));
    // On a real sound card, each press is as late as the one before.
    let lag = if dice.chance(35) { Some(dice.between(5.0, 120.0)) } else { None };
    while at < frames && presses.len() < 30 {
        let late = match dice.below(20) {
            _ if lag.is_some() => lag.unwrap_or(0.0),
            0..=8 => 0.0,
            9..=14 => dice.between(1.0, 15.0),
            15..=18 => dice.between(15.0, 120.0),
            _ => dice.between(100.0, 1200.0),
        };
        if dice.chance(4) {
            // A loop in whole beats whose start isn't on a beat (rule 28).
            let out = at + ms(dice.between(20.0, 1500.0));
            let again = What::Quantize(dice.chance(75));
            for what in [What::LoopExit, What::Quantize(false), What::LoopIn, again] {
                presses.push(press(at, what));
            }
            presses.push(press(out, What::LoopOut));
            at = out + ms(dice.between(0.0, 100.0));
            continue;
        }
        if dice.chance(4) {
            // A short loop, an Exit that can come after the jump, and another press just after it (rule 29).
            let late = dice.between(20.0, 100.0);
            presses.push(press(at, What::LoopBeats(dice.pick(&[0.5, 1.0]))));
            at += ms(dice.between(100.0, 600.0));
            let next = dice.pick(&[What::Play, What::LoopIn, What::LoopBeats(0.5), What::LoopBeats(1.0)]);
            for what in [What::LoopExit, next] {
                presses.push(PressPlan { what, at, heard: at.saturating_sub(ms(late)) });
                at += ms(dice.between(0.0, 60.0));
            }
            continue;
        }
        let mut one = what(&mut dice, tracks.len());
        // Each start and stop during a turn is a place where the rules leave a little open, so there are fewer of them.
        if family == Family::Nudged && matches!(one, What::Play | What::CueUp | What::Load(_)) && dice.chance(70) {
            one = What::Jump(1.0);
        }
        // Sometimes something comes in the 2 ms of a start.
        let soon = one == What::Play && dice.chance(40);

        presses.push(PressPlan { what: one, at, heard: at.saturating_sub(ms(late)) });
        at += ms(match dice.below(10) {
            _ if soon => dice.between(0.0, 2.0),
            0 | 1 => 0.0,
            2 | 3 => dice.between(0.0, 12.0),
            4 | 5 => dice.between(5.0, 60.0),
            _ => dice.between(20.0, 350.0),
        });
    }
    let nudges = if family == Family::Nudged { turns(&mut dice, rate, frames) } else { Vec::new() };
    let mut rates = Vec::new();
    if family == Family::Uneven && dice.chance(30) {
        rates.push((dice.below(frames), dice.pick(&[8000, 16_000, 11_025])));
    }
    let wheel = if dice.chance(75) { Wheel::JOG } else { Wheel::TRACKPAD };
    let blend = if dice.chance(40) { Some(dice.pick(&[5.0, 20.0, 40.0])) } else { None };
    Plan { rate, wheel, blend, tracks, presses, nudges, rates, frames }
}

fn number(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.parse().ok()
}

fn seeds(usual: u64) -> std::ops::Range<u64> {
    match number("DECK_SEED") {
        Some(one) => one..one + 1,
        None => 0..number("DECK_SCRIPTS").unwrap_or(usual),
    }
}

/// Runs `work` for each seed on a few threads. The answers are in the order of the seeds, on any machine.
fn each<T: Send>(seeds: std::ops::Range<u64>, work: &(dyn Fn(u64) -> T + Sync)) -> Vec<(u64, T)> {
    let next = AtomicU64::new(seeds.start);
    let all = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(2, usize::from).min(6) {
            scope.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= seeds.end {
                        return;
                    }
                    let answer = work(seed);
                    all.lock().unwrap().push((seed, answer));
                }
            });
        }
    });
    let mut all = all.into_inner().unwrap();
    all.sort_by_key(|(seed, _)| *seed);
    all
}

/// A size for the blocks, different from script to script.
fn block(seed: u64) -> usize {
    [64, 127, 256, 512, 33][seed as usize % 5]
}

fn fails(plan: &Plan, family: Family, make: Make, size: usize) -> Option<String> {
    match family {
        Family::Whole | Family::Nudged => fault(plan, &make, size),
        Family::Uneven | Family::Locked => status_fault(plan, &make, size),
    }
}

/// The first scripts that a deck plays in another way than the reference deck.
fn judge(family: Family, usual: u64, make: Make) {
    // A deck that stops with an error is a difference like any other, and it is printed below.
    let wrong: Vec<u64> = each(seeds(usual), &|seed| fails(&random_plan(seed, family), family, make, block(seed)))
        .into_iter()
        .filter_map(|(seed, found)| found.map(|_| seed))
        .collect();
    let Some(first) = wrong.first() else { return };
    let size = block(*first);
    let short = smallest(random_plan(*first, family), &|plan| fails(plan, family, make, size).is_some());
    let why = fails(&short, family, make, size).unwrap_or_default();
    panic!(
        "{} of {} scripts of the family {family:?} differ: {:?}. DECK_SEED={first}, blocks of {size}: {why}\n{short:#?}",
        wrong.len(),
        seeds(usual).count(),
        &wrong[..wrong.len().min(20)],
    );
}

fn count(family: Family) -> u64 {
    SCRIPTS.iter().find(|one| one.0 == family).map_or(0, |one| one.1)
}

#[test]
fn whole() {
    judge(Family::Whole, count(Family::Whole), engine);
}

#[test]
fn nudged() {
    judge(Family::Nudged, count(Family::Nudged), engine);
}

#[test]
fn uneven() {
    judge(Family::Uneven, count(Family::Uneven), engine);
}

#[test]
fn locked() {
    judge(Family::Locked, count(Family::Locked), with_key_lock);
}

#[test]
fn blocks_of_any_size_sound_the_same() {
    for (family, usual) in SCRIPTS {
        let make = if family == Family::Locked { with_key_lock } else { engine };
        let wrong = each(seeds(usual / 8), &|seed| {
            let plan = random_plan(seed, family);
            let sounds = Sounds::of(&plan);
            let one = record(&plan, &sounds, &make, &Blocks::Same(64));
            [Blocks::Same(512), Blocks::Cycle(vec![1, 127, 256, 33])].iter().any(|blocks| {
                let other = record(&plan, &sounds, &make, blocks);
                one.sound != other.sound || one.blocks.last().map(|b| b.status) != other.blocks.last().map(|b| b.status)
            })
        });
        let wrong: Vec<u64> = wrong.into_iter().filter_map(|(seed, wrong)| wrong.then_some(seed)).collect();
        assert!(wrong.is_empty(), "{family:?}: another block size sounds different for the seeds {wrong:?}");
    }
}

/// Without this, a random test can pass because nothing happens in it.
#[test]
fn the_interesting_places_are_reached() {
    let mut counts = vec![0u64; Event::ALL.len()];
    for (family, usual) in SCRIPTS {
        let all = each(seeds(usual), &|seed| {
            let plan = random_plan(seed, family);
            let wanted = wanted(&plan, &Sounds::of(&plan));
            let reached: Vec<Event> = wanted.reached().collect();
            (wanted.deck.unsure(), reached)
        });
        let open: Vec<&str> = all.iter().filter_map(|(_, one)| one.0).collect();
        let mut why: Vec<(&str, usize)> = Vec::new();
        for reason in &open {
            match why.iter_mut().find(|one| one.0 == *reason) {
                Some(one) => one.1 += 1,
                None => why.push((reason, 1)),
            }
        }
        why.sort_by_key(|one| std::cmp::Reverse(one.1));
        println!("{family:?}: {} of {} scripts are open: {why:?}", open.len(), all.len());
        let most = if family == Family::Nudged { 6 } else { 10 };
        assert!(open.len() * most <= all.len(), "{family:?}: too many scripts are open: {why:?}");
        for (_, (_, reached)) in all.iter().filter(|(_, one)| one.0.is_none()) {
            for event in reached {
                counts[*event as usize] += 1;
            }
        }
    }
    let listed: Vec<String> = Event::ALL.iter().map(|event| format!("{event:?} {}", counts[*event as usize])).collect();
    println!("{}", listed.join(", "));
    if number("DECK_SEED").is_none() {
        for event in Event::ALL {
            // A track rarely ends just after a jump. `jump_edges.rs` has a test for that.
            let least = if event == Event::EndDuringBlend { 0 } else { 3 };
            assert!(counts[event as usize] >= least, "{event:?} was reached in {} scripts", counts[event as usize]);
        }
    }
}

/// Each mistake is put into the reference deck, and the random scripts must notice it.
#[test]
fn planted_mistakes_are_found() {
    let mut missed = Vec::new();
    for mistake in Mistake::ALL {
        let make = move |rate: u32| -> Box<dyn Deck> { Box::new(Reference::with(rate, mistake)) };
        let family = match mistake {
            Mistake::NudgeOfTheBlock | Mistake::LimitOnlyDelays | Mistake::PausedNudgeKept => Family::Nudged,
            _ => Family::Whole,
        };
        let finds = |seed: u64| fault(&random_plan(seed, family), &make, block(seed)).is_some();
        // A few at a time, and no more once it is found.
        let first = (0..count(family) / 6).find_map(|part| {
            let found = each(part * 6..part * 6 + 6, &finds);
            found.into_iter().find(|one| one.1).map(|one| one.0)
        });
        match first {
            Some(seed) => println!("{mistake:?} is found by script {seed} of the family {family:?}"),
            None => missed.push(mistake),
        }
    }
    assert!(missed.is_empty(), "these mistakes pass the random scripts: {missed:?}");
}

/// The older presses alone. The engine without the new ones already did the same as the reference deck here, apart from the
/// new `Status::loop_beats` and the rest of rule 77. So this also checks the reference deck.
#[test]
fn without_the_new_presses() {
    let old = |seed: u64| {
        let mut plan = random_plan(seed, Family::Whole);
        plan.presses.retain(|press| {
            use What::{Bend, Jump, LoopBeats, LoopDouble, LoopHalve};
            !matches!(press.what, Jump(_) | LoopBeats(_) | LoopHalve | LoopDouble | Bend(_))
        });
        plan
    };
    let wrong = each(seeds(60), &|seed| fault(&old(seed), &engine, block(seed)));
    let wrong: Vec<(u64, String)> = wrong.into_iter().filter_map(|(seed, found)| Some((seed, found?))).collect();
    for (seed, why) in &wrong {
        println!("DECK_SEED={seed}: {}", why.replace('\n', " "));
    }
    let Some((seed, why)) = wrong.first() else { return };
    let short = smallest(old(*seed), &|plan| fault(plan, &engine, block(*seed)).is_some());
    panic!("{} scripts differ. Seed {seed}, blocks of {}: {why}\n{short:#?}", wrong.len(), block(*seed));
}

/// The comparison itself: the reference deck without a mistake passes, also in blocks.
#[test]
fn the_reference_deck_agrees_with_itself() {
    for family in [Family::Whole, Family::Nudged, Family::Uneven] {
        let wrong = each(seeds(40), &|seed| fails(&random_plan(seed, family), family, reference, block(seed)));
        for (seed, found) in wrong {
            assert!(found.is_none(), "{family:?} {seed}: {found:?}");
        }
    }
}
