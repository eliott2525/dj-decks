//! Random slip, repeatable from a number: every press, the hand and the nudges, at the same moments or near each other.
//!
//! - The real deck must have the state, the place and the ghost of the reference deck of `slip_reference/`.
//! - It must give the same sound at every block size, bit for bit.
//! - It must give every old track back once. `run` checks that nothing is reserved or freed while it plays, and that the
//!   deck keeps no other way to reach a track.
//!
//! A script is skipped when the rules leave its answer open, or when it hangs on the last digit of a fraction. The test
//! counts them.
//!
//! When scripts fail, the test prints all their numbers. It makes the first few shorter as long as they still fail, and
//! prints what is left.
//!
//! - `DECK_SCRIPTS=20000` plays that many scripts, and with `DECK_FROM=5000` they begin at that number. So a long run can
//!   be split.
//! - `DECK_SEED=1234` plays only that one.

mod slip_reference;

use deck_bench::measure;
use deck_bench::run::{Blocks, Recording, run};
use deck_core::{Engine, Hand, Nudge, Wheel};
use slip_reference::Mistake;
use slip_reference::deck::Reached;
use slip_reference::plan::{Plan, PressPlan, TrackPlan, What, difference, script, wanted};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Scripts in a normal run.
const SCRIPTS: u64 = 400;
/// How many failing scripts are made shorter and shown.
const SHOWN: usize = 6;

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

    fn between(&mut self, from: f64, to: f64) -> f64 {
        from + (to - from) * self.below(1 << 30) as f64 / (1u64 << 30) as f64
    }
}

/// No more digits than a sum of many touches can hold. How long a deck rests must not hang on a rounding.
fn short(gone: f64) -> f64 {
    (gone * f64::from(1 << 20)).round() / f64::from(1 << 20)
}

fn random_plan(seed: u64) -> Plan {
    let mut dice = Dice(seed.wrapping_mul(0x2545_f491_4f6c_dd1d) ^ 0x511b);
    // A slow card makes more happen in fewer frames.
    let rate = dice.pick(&[8_000, 8_000, 8_000, 8_000, 8_000, 16_000]);
    let ms = |ms: f64| (ms * f64::from(rate) / 1000.0) as u64;
    let end = ms(dice.between(1_200.0, 3_000.0));
    let wheel = dice.pick(&[Wheel::TRACKPAD, Wheel::JOG]);

    let mut hands: Vec<Hand> = Vec::new();
    let mut at = ms(dice.between(20.0, 500.0));
    for touch in 1..=dice.below(6) {
        let begins = at;
        let ends = begins + ms(if dice.chance(15) { dice.between(0.0, 12.0) } else { dice.between(20.0, 400.0) });
        let speed = dice.pick(&[0.0, 0.0, 1.0, -1.0, 2.5, -3.0, 0.3]) * dice.between(0.5, 1.0);
        let gone = |n: u64| short(speed * (n - begins) as f64 / f64::from(rate));
        while at < ends {
            hands.push(Hand { touch, at, gone: gone(at), on: true });
            at += ms(dice.between(0.3, 1.0) * wheel.gap).max(1);
        }
        if begins == ends {
            hands.push(Hand { touch, at: ends, gone: 0.0, on: true });
        }
        // Sometimes the release is lost, and the next touch ends this one (rule 60).
        if !dice.chance(8) {
            hands.push(Hand { touch, at: ends, gone: gone(ends), on: false });
        }
        at = ends + ms(if dice.chance(30) { dice.between(0.2, 15.0) } else { dice.between(20.0, 500.0) }).max(1);
    }

    let mut nudges = Vec::new();
    if dice.chance(50) {
        let mut gone = 0.0;
        for _ in 0..1 + dice.below(3) {
            let (from, speed) = (dice.below(end), dice.between(-0.3, 0.3));
            let from = nudges.last().map_or(from, |last: &Nudge| from.max(last.at + ms(60.0)));
            let (mut n, before, to) = (from, gone, from + ms(dice.between(20.0, 200.0)));
            while n < to {
                gone = short(before + speed * (n - from) as f64 / f64::from(rate));
                nudges.push(Nudge { at: n, gone });
                n += ms(0.8 * wheel.gap).max(1);
            }
        }
    }

    let first = |what| PressPlan { what, at: 0, heard: 0 };
    let mut presses = vec![first(What::Load(0))];
    if dice.chance(50) {
        presses.push(first(What::Quantize(true)));
    }
    // Sometimes a loop is on before slip is.
    let old_loop = dice.chance(20);
    if !old_loop && dice.chance(85) {
        presses.push(first(What::Slip(true)));
    }
    if old_loop || dice.chance(92) {
        presses.push(first(What::Play));
    }
    if !old_loop && dice.chance(8) {
        // An action while the first start still rises.
        let (what, at) = (dice.pick(&[What::Play, What::LoopBeats(1.0)]), dice.below(ms(2.0)));
        presses.push(PressPlan { what, at, heard: at });
    }
    if old_loop {
        let size = dice.pick(&[1.0, 2.0, 4.0]);
        presses.push(PressPlan { what: What::LoopBeats(size), at: ms(5.0), heard: ms(5.0) });
        presses.push(PressPlan { what: What::Slip(true), at: ms(8.0), heard: ms(8.0) });
    }
    let mut moments: Vec<u64> = (0..4 + dice.below(18))
        .map(|_| {
            if hands.is_empty() || dice.chance(65) {
                return ms(10.0) + dice.below(end - ms(10.0));
            }
            let near = hands[dice.below(hands.len() as u64) as usize].at;
            match dice.below(3) {
                0 => near,
                1 => near + dice.below(ms(12.0)),
                // The first hand comes at 20 ms or later.
                _ => near - dice.below(ms(10.0)),
            }
        })
        .collect();
    moments.sort_unstable();
    // Sometimes two at the same frame.
    for i in 1..moments.len() {
        if dice.chance(8) {
            moments[i] = moments[i - 1];
        }
    }
    // Sometimes inside a start or a move of the tempo that has just begun.
    for i in 1..moments.len() {
        if dice.chance(12) {
            let longest = dice.pick(&[2.0, 10.0]);
            moments[i] = moments[i].min(moments[i - 1] + dice.below(ms(longest)));
        }
    }
    moments.sort_unstable();
    // Sometimes a loop whose start is not on a beat: it is marked before quantize is on. And sometimes near the end of the
    // track, where not every number of beats fits (rule 28).
    let short = dice.chance(28);
    let mut tracks = vec![random_track(&mut dice, rate, short)];
    if short || dice.chance(20) {
        let long = tracks[0].frames as f64 * 1_000.0 / f64::from(tracks[0].rate);
        let from = if short { ms(long - dice.between(70.0, 370.0)) } else { ms(20.0) + dice.below(end / 2) };
        let to = if short { ms(long - dice.between(5.0, 60.0)) } else { from + ms(dice.between(20.0, 300.0)) };
        let on_beat = dice.chance(30);
        moments.retain(|at| !(from..to + ms(5.0)).contains(at) && !(short && *at < from));
        let mut add = |what, at| presses.push(PressPlan { what, at, heard: at });
        add(What::Quantize(on_beat), from);
        add(What::LoopIn, from);
        add(What::Quantize(true), from);
        add(What::LoopOut, to);
        if dice.chance(35) {
            // Cue in a pause that comes somewhere in the loop (rule 34).
            let pause = to + dice.below(ms(200.0));
            add(What::Play, pause);
            add(What::CueDown, pause + ms(10.0));
            add(What::CueUp, pause + ms(20.0));
        } else if dice.chance(60) {
            add(dice.pick(&[What::LoopHalve, What::LoopDouble, What::Jump(1.0)]), to + dice.below(ms(150.0)));
        }
        if short {
            hands.retain(|hand| hand.at > to);
            // A touch whose beginning is gone still counts.
            nudges.retain(|nudge| nudge.at > to);
        }
    }
    let mut loads = 1;
    let mut held = false;
    let delay = if dice.chance(60) { 0 } else { dice.below(ms(25.0)) };
    for at in moments {
        let what = match dice.below(100) {
            _ if held && dice.chance(50) => What::CueUp,
            0..22 => What::Play,
            22..40 => What::LoopBeats(dice.pick(&[0.25, 0.5, 1.0, 1.0, 2.0, 2.0, 4.0, 0.75, f64::NAN])),
            40..45 => What::LoopIn,
            45..51 => What::LoopOut,
            51..63 => What::LoopExit,
            63..68 => What::LoopHalve,
            68..72 => What::LoopDouble,
            72..79 => What::Jump(dice.pick(&[1.0, -1.0, 4.0, -4.0, 0.5, 16.0, 0.0])),
            79..86 => What::Tempo(dice.pick(&[0.0, 0.04, -0.08, 0.16, -0.16, 0.013, 9.0, f64::NAN])),
            86..89 => What::Bend(dice.pick(&[0.0, 0.02, -0.04, 0.16, f64::NAN])),
            89..94 => What::Slip(dice.chance(75)),
            94..96 if !held => What::CueDown,
            96..97 => What::Quantize(dice.chance(50)),
            97..98 => What::KeyLock(dice.chance(50)),
            98..100 if at + ms(30.0) < end && loads < 3 => {
                loads += 1;
                What::Load(loads - 1)
            }
            _ => What::Play,
        };
        held = what == What::CueDown || (held && what != What::CueUp);
        presses.push(PressPlan { what, at, heard: at.saturating_sub(delay) });
        // Sometimes Exit comes at the very frame of Play, and sometimes Cue comes in a pause.
        if what == What::Play && dice.chance(12) {
            presses.push(PressPlan { what: What::LoopExit, at, heard: at.saturating_sub(delay) });
        } else if what == What::Play && dice.chance(8) {
            let at = at + dice.below(ms(60.0));
            presses.push(PressPlan { what: What::CueDown, at, heard: at });
            presses.push(PressPlan { what: What::CueUp, at: at + ms(20.0), heard: at + ms(20.0) });
        }
        // Sometimes the owner is quick after a start or a return: inside its 2 ms, or before it came out of the speaker.
        // And sometimes inside the 10 ms of a move of the tempo.
        if matches!(what, What::Play | What::LoopExit | What::Tempo(_)) && dice.chance(30) {
            let what = dice.pick(&[What::Play, What::Play, What::LoopBeats(0.5), What::LoopIn]);
            let longest = dice.pick(&[2.0, 8.0, 20.0]);
            let at = at + dice.below(ms(longest));
            presses.push(PressPlan { what, at, heard: at.saturating_sub(delay) });
        }
    }
    tracks.extend((1..loads).map(|_| random_track(&mut dice, rate, false)));
    // Sometimes the tempo moves while the speed comes back after a hand (rules 59 and 65).
    let releases: Vec<u64> = hands.iter().filter(|hand| !hand.on).map(|hand| hand.at).collect();
    if !releases.is_empty() && dice.chance(20) {
        let at = dice.pick(&releases) + dice.below(ms(37.0));
        presses.push(PressPlan { what: What::Tempo(dice.pick(&[0.05, -0.12])), at, heard: at });
    }
    presses.sort_by_key(|press| press.at);
    Plan { rate, wheel, tracks, presses, hands, nudges, frames: end }
}

fn random_track(dice: &mut Dice, card: u32, short: bool) -> TrackPlan {
    let rate = if dice.chance(75) { card } else { dice.pick(&[8_000, 16_000]) };
    // Often the end comes while the ghost runs.
    let seconds = if short { 0.8 } else { dice.pick(&[0.8, 1.5, 5.0, 8.0]) };
    let frames = (seconds * f64::from(rate)) as usize + 11;
    // Whole frames for each size down to a quarter.
    let gap = 4 * dice.pick(&[150, 200, 250]) * u64::from(rate) / 8_000;
    // Sometimes live drums: no two beats next to each other are the same length.
    let drift = if dice.chance(35) { gap / 20 * 4 } else { 0 };
    let place = |beat: u64| beat * gap + beat % 3 * drift + 16;
    let mut beats: Vec<f64> = (0..frames as u64 / gap).map(|beat| place(beat) as f64).collect();
    let mut frames = frames;
    if short && dice.chance(45) {
        // The track ends in the middle of the frame of its last beat. A loop up to there ends one frame after it (rule 28).
        beats.iter_mut().for_each(|beat| *beat += 0.75);
        frames = beats.last().map_or(frames, |last| *last as usize);
    }
    TrackPlan { rate, frames, beats }
}

fn number(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.parse().ok()
}

fn seeds(count: u64) -> std::ops::Range<u64> {
    match number("DECK_SEED") {
        Some(seed) => seed..seed + 1,
        None => {
            let from = number("DECK_FROM").unwrap_or(0);
            from..from + number("DECK_SCRIPTS").unwrap_or(count)
        }
    }
}

fn blocks(which: u64) -> Blocks {
    match which % 5 {
        0 => Blocks::Same(1),
        1 => Blocks::Same(64),
        2 => Blocks::Same(127),
        3 => Blocks::Same(512),
        _ => Blocks::Cycle(vec![0, 300, 3, 64, 1]),
    }
}

fn played(plan: &Plan, blocks: &Blocks) -> Recording {
    run(&mut Engine::new(plan.rate), &script(plan), blocks)
}

/// What is wrong with the real deck in a plan. `Err` says why the rules leave the plan open.
fn fault(plan: &Plan, which: u64) -> Result<Option<String>, &'static str> {
    let wanted = wanted(plan.rate, &script(plan), None);
    if let Some(why) = wanted.deck.unsure {
        return Err(why);
    }
    let checks = || {
        let one = played(plan, &blocks(which));
        if let Some(what) = difference(&wanted, &one) {
            return Some(what);
        }
        let two = played(plan, &blocks(which + 1));
        if let Some(n) = measure::first_difference(&one.sound, &two.sound, 0.0) {
            return Some(format!("{:?} and {:?} differ at output frame {n}", blocks(which), blocks(which + 1)));
        }
        let [one_end, two_end] = [&one, &two].map(|one| one.blocks.last().map(|block| block.status));
        if one_end != two_end {
            return Some(format!("two block sizes end in another way: {one_end:?} and {two_end:?}"));
        }
        let loads = plan.presses.iter().filter(|press| matches!(press.what, What::Load(_))).count();
        let back = one.returned.len();
        (back + 1 != loads).then(|| format!("{loads} tracks were loaded, and {back} came back"))
    };
    Ok(catch_unwind(AssertUnwindSafe(checks)).unwrap_or_else(|why| {
        let text = why.downcast_ref::<String>().cloned().or_else(|| why.downcast_ref::<&str>().map(|s| s.to_string()));
        Some(format!("it stopped: {}", text.unwrap_or_default()))
    }))
}

/// Makes a plan shorter as long as it still fails.
fn smallest(mut plan: Plan, fails: &dyn Fn(&Plan) -> bool) -> Plan {
    loop {
        let before = plan.clone();
        for i in (1..plan.presses.len()).rev() {
            let mut less = plan.clone();
            less.presses.remove(i);
            if fails(&less) {
                plan = less;
            }
        }
        for touch in 1..8 {
            let mut less = plan.clone();
            less.hands.retain(|hand| hand.touch != touch);
            if fails(&less) {
                plan = less;
            }
        }
        let less = Plan { nudges: Vec::new(), ..plan.clone() };
        if fails(&less) {
            plan = less;
        }
        for frames in [plan.frames / 2, plan.frames * 3 / 4, plan.frames * 19 / 20] {
            let less = Plan { frames, ..plan.clone() };
            // Every load needs time to give the old track back.
            if less.presses.iter().all(|press| press.at + u64::from(plan.rate) / 50 < frames) && fails(&less) {
                plan = less;
                break;
            }
        }
        if plan == before {
            return plan;
        }
    }
}

/// On four threads.
fn everywhere<T: Send>(seeds: std::ops::Range<u64>, work: impl Fn(u64) -> T + Sync) -> Vec<T> {
    let (work, seeds) = (&work, &seeds);
    std::thread::scope(|scope| {
        let part = |part| move || seeds.clone().filter(|seed| seed % 4 == part).map(work).collect::<Vec<T>>();
        let threads: Vec<_> = (0..4).map(|i| scope.spawn(part(i))).collect();
        threads.into_iter().flat_map(|one| one.join().unwrap_or_else(|why| std::panic::resume_unwind(why))).collect()
    })
}

#[test]
fn the_real_deck_does_what_the_reference_says() {
    let found = everywhere(seeds(SCRIPTS), |seed| (seed, fault(&random_plan(seed), seed)));
    let mut open: HashMap<&str, u64> = HashMap::new();
    let mut faults = Vec::new();
    for (seed, one) in &found {
        match one {
            Err(why) => *open.entry(why).or_insert(0) += 1,
            Ok(None) => {}
            Ok(Some(what)) => {
                let what = what.lines().next().unwrap_or_default();
                println!("script {seed} fails: {what}");
                faults.push(*seed);
            }
        }
    }
    println!("{} scripts, open: {open:?}", found.len());
    for seed in faults.iter().take(SHOWN) {
        let small = smallest(random_plan(*seed), &|plan| matches!(fault(plan, *seed), Ok(Some(_))));
        let what = fault(&small, *seed).ok().flatten().unwrap_or_default();
        println!("script {seed}, in {:?}: {what}\n{small:?}", blocks(*seed));
    }
    assert!(faults.is_empty(), "{} scripts fail: {faults:?}", faults.len());
}

/// The reference deck alone: the scripts come to all the difficult places, and few of them are open.
#[test]
fn the_scripts_reach_every_difficult_place() {
    if number("DECK_SEED").is_some() {
        return;
    }
    let found = everywhere(seeds(SCRIPTS), |seed| {
        let plan = random_plan(seed);
        let wanted = wanted(plan.rate, &script(&plan), None);
        match wanted.deck.unsure {
            Some(why) => Err(why),
            None => Ok(wanted.deck.reached().to_vec()),
        }
    });
    let mut open: HashMap<&str, u64> = HashMap::new();
    let mut reached: HashMap<Reached, u64> = HashMap::new();
    for one in &found {
        match one {
            Err(why) => *open.entry(why).or_insert(0) += 1,
            Ok(places) => places.iter().for_each(|place| *reached.entry(*place).or_insert(0) += 1),
        }
    }
    println!("{} scripts, open: {open:?}\n{reached:?}", found.len());
    assert!(open.values().sum::<u64>() * 5 <= found.len() as u64, "too many scripts are open: {open:?}");
    let rare: Vec<_> = Reached::ALL.into_iter().filter(|place| reached.get(place).is_none_or(|n| *n < 3)).collect();
    assert!(rare.is_empty(), "fewer than 3 scripts reach {rare:?}");
}

/// A deck with a mistake must be told apart from a right one by its state, its place or its ghost. The mistakes that one
/// only hears are for `slip_kicks.rs` and `slip_rules.rs`.
#[test]
fn every_planted_mistake_is_caught() {
    let mut missed = Vec::new();
    for mistake in Mistake::ALL.into_iter().filter(|mistake| !Mistake::ONLY_HEARD.contains(mistake)) {
        let caught = (0..SCRIPTS).find(|seed| {
            let plan = random_plan(*seed);
            let script = script(&plan);
            let right = wanted(plan.rate, &script, None);
            right.deck.unsure.is_none()
                && difference(&right, &wanted(plan.rate, &script, Some(mistake)).recording).is_some()
        });
        println!("{mistake:?} is caught by script {caught:?}");
        if caught.is_none() {
            missed.push(mistake);
        }
    }
    assert!(missed.is_empty(), "no script catches {missed:?}");
}
