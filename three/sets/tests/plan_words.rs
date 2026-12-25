//! What a plan says about itself must be true: its diary, the moment of each failure, and how often something fails.

use deck_sets::plan::follow::Event;
use deck_sets::plan::world::World;
use deck_sets::plan::{Do, Plan, Trouble, What, Who};
use mixer_core::{Channel, Control};
use std::collections::BTreeMap;

/// Which seeds. `PLAN_SEEDS=1000` takes others than usual.
fn seeds(many: u64) -> std::ops::Range<u64> {
    let first = std::env::var("PLAN_SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    first..first + many
}

const FEW: Trouble = Trouble::Random { per_hour: 6.0 };
const MANY: Trouble = Trouble::Random { per_hour: 60.0 };

/// The moments that a failure can be said to have, and a part of the words for each of them.
const WORDS: [&str; 13] = [
    "blend",
    "bass swap",
    "slider has just reached 0|slider has reached 0",
    "slider moves|slider has moved",
    "song loads|began to load",
    "first second of a song",
    "in a loop$|after a loop$",
    "loop below 1/8",
    "scratch",
    "only song|only one song",
    "tail of",
    "only in the headphones",
    "nearly over|near the end of a song",
];

fn which(moment: &str) -> Option<usize> {
    let has = |part: &str| part.strip_suffix('$').map_or(moment.contains(part), |end| moment.ends_with(end));
    WORDS.iter().position(|words| words.split('|').any(has))
}

/// From when to when each of these things was true. A crash or a hand that lets go comes at the very end of it.
fn times(plan: &Plan) -> [Vec<(f64, f64)>; WORDS.len()] {
    let mut times: [Vec<(f64, f64)>; WORDS.len()] = Default::default();
    // Where in its list the span is that isn't over yet.
    let mut open = [None; WORDS.len()];
    let mut stands = |world: &World, of: usize, yes: bool, times: &mut [Vec<(f64, f64)>; WORDS.len()]| {
        if yes && open[of].is_none() {
            open[of] = Some(times[of].len());
            times[of].push((world.now, world.now));
        }
        if let Some(n) = open[of] {
            times[of][n].1 = world.now;
        }
        if !yes {
            open[of] = None;
        }
    };
    plan.follow(|world, event| {
        let now = world.now;
        let sounds = |on| world.deck(on).is_some_and(|deck| deck.sounds());
        let room = |on| world.open(on) && sounds(on);
        let any = |yes: &dyn Fn(Channel) -> bool| Channel::ALL.into_iter().any(yes);
        let looped = |on, least: f64| {
            world.deck(on).and_then(|deck| deck.looping.map(|l| l.long < deck.gap() * least)).unwrap_or(false)
        };
        let rings = |on| world.knob(Control::Echo(on)) + world.knob(Control::Reverb(on)) > 0.0;
        let nearly_over = |on| world.deck(on).is_some_and(|deck| deck.left() < 30.0);
        stands(world, 0, room(Channel::A) && room(Channel::B), &mut times);
        stands(world, 6, any(&|on| sounds(on) && looped(on, 1e9)), &mut times);
        stands(world, 7, any(&|on| sounds(on) && looped(on, 0.124)), &mut times);
        stands(world, 9, room(Channel::A) != room(Channel::B), &mut times);
        stands(world, 10, any(&rings), &mut times);
        stands(world, 11, any(&|on| sounds(on) && !room(on)), &mut times);
        stands(world, 12, any(&|on| sounds(on) && nearly_over(on)), &mut times);
        match event {
            Event::Press(_, step) => match step.what {
                Do::Load(_) => times[4].push((now, now + 1.0)),
                Do::Play => times[5].push((now, now + 1.0)),
                Do::Scratch(lasts, ..) => times[8].push((now, now + lasts)),
                _ => {}
            },
            Event::Turn(turn) => match turn.control {
                // It is over when both hands are: 4 beats at most, and the failure is in the middle of them.
                Control::Low(_) => times[1].push((now - 0.02, now + 0.02)),
                Control::Slider(_) => {
                    // A hand needs a moment to begin, and it doesn't send a place that it had already.
                    times[3].push((now - 0.1, now + 0.1));
                    if turn.value < 0.01 {
                        times[2].push((now, now + 0.05));
                    }
                }
                Control::Echo(_) | Control::Reverb(_) if turn.value == 0.0 => times[10].push((now, now + 2.5)),
                _ => {}
            },
            _ => {}
        }
    });
    times
}

/// Counts the failures of a plan whose words aren't true, for each kind of moment.
fn not_true(plan: &Plan, seed: u64, table: &mut BTreeMap<String, (usize, usize)>, some: &mut Vec<String>) {
    let times = times(plan);
    for f in &plan.failures {
        let Some(of) = which(&f.moment) else {
            table.entry(f.moment.clone()).or_default().0 += 1;
            continue;
        };
        // The words say it when it comes only after that.
        let after = if f.moment.starts_with("less than 1 s after") { 1.0 } else { 1e-3 };
        let right = times[of].iter().any(|(from, to)| from - 1e-3 <= f.at && f.at <= to + after);
        let one = table.entry(f.moment.clone()).or_default();
        one.0 += 1;
        if !right {
            one.1 += 1;
            some.push(format!("seed {seed} at {:.3}: {:?} {}", f.at, f.what, f.moment));
        }
    }
}

#[test]
fn a_failure_comes_when_its_words_say() {
    let mut wrong = 0;
    for (name, trouble) in [
        ("worst", Trouble::Worst),
        ("random:6", FEW),
        ("random:60", MANY),
        ("only the mixer", Trouble::Only(What::Crash(Who::Mixer))),
        ("only player A", Trouble::Only(What::Freeze(Who::Player(Channel::A)))),
    ] {
        let (mut table, mut some) = (BTreeMap::new(), Vec::new());
        for seed in seeds(100) {
            not_true(&Plan::make(seed, 120.0, trouble), seed, &mut table, &mut some);
        }
        println!("== {name}");
        table.iter().for_each(|(words, (all, no))| println!("{no:>5} of {all:>5} not {words}"));
        some.iter().take(25).for_each(|one| println!("          {one}"));
        wrong += some.len();
    }
    assert_eq!(wrong, 0, "failures came at another moment than their words say");
}

/// A player that fails during a scratch must have got that scratch.
#[test]
fn a_scratch_of_the_diary_is_in_the_script() {
    let (mut all, mut gone) = (0, Vec::new());
    for seed in seeds(100) {
        let plan = Plan::make(seed, 120.0, Trouble::Worst);
        for (at, _) in plan.diary.iter().filter(|(_, words)| words.starts_with("Scratches")) {
            all += 1;
            let mut steps = plan.lives.iter().flatten().flat_map(|life| &life.steps);
            if !steps.any(|step| matches!(step.what, Do::Scratch(..)) && (step.at - at).abs() < 1e-3) {
                gone.push(format!("seed {seed} at {at:.3}"));
            }
        }
    }
    println!("{} of {all} scratches are missing", gone.len());
    assert!(all > 200 && gone.is_empty(), "{} of {all} scratches are in no script: {gone:?}", gone.len());
}

/// `random:6` means six in an hour. What would break a thing that is broken already is left out, so there are a few less.
#[test]
fn random_fails_as_often_as_it_says() {
    for (per_hour, least) in [(2.0, 0.9), (6.0, 0.9), (20.0, 0.8), (60.0, 0.6)] {
        let made = seeds(100).map(|seed| Plan::make(seed, 120.0, Trouble::Random { per_hour }).failures.len());
        let share = made.sum::<usize>() as f64 / (200.0 * per_hour);
        println!("random:{per_hour}: {share:.3} of what it says");
        assert!((least..1.1).contains(&share), "random:{per_hour} fails {share:.2} times as often as it says");
    }
}
