//! Counts at which moments things fail in finished plans. It looks at how everything stands then, and not at the words that
//! the plan has for it.

use super::follow::Event;
use super::world::{World, place};
use super::{Failure, Plan, What, Who};
use mixer_core::{Channel, Control};

/// What can fail. Both players are the same here.
pub const KINDS: [&str; 11] = [
    "crash",
    "freeze",
    "cable",
    "stick",
    "mixer crash",
    "mixer freeze",
    "card",
    "card stalls",
    "hands",
    "disk",
    "busy",
];

/// For what fails on one player, its own deck counts, and for everything else any of the two.
pub const MOMENTS: [&str; 19] = [
    "first 5 s of the set",
    "last 5 s of the set",
    "a song loads (1 s)",
    "first second of a song",
    "last 30 s of a song",
    "only song in the room",
    "both songs in the room",
    "the bass goes over (0.3 s)",
    "a slider moves",
    "a slider was just closed",
    "in a loop",
    "in a loop below 1/8",
    "a hand scratches",
    "only in the headphones",
    "tail of echo or reverb",
    "something else is broken",
    "just after a player began (1 s)",
    "just before a mixer begins (1 s)",
    "just after a mixer began (2 s)",
];

/// How often each kind fails at each moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counts {
    pub of: [[usize; KINDS.len()]; MOMENTS.len()],
    pub all: [usize; KINDS.len()],
}

fn kind(what: What) -> (usize, Option<Channel>) {
    match what {
        What::Crash(Who::Player(on)) => (0, Some(on)),
        What::Freeze(Who::Player(on)) => (1, Some(on)),
        What::Cable(on) => (2, Some(on)),
        What::Stick(on) => (3, Some(on)),
        What::Crash(Who::Mixer) => (4, None),
        What::Freeze(Who::Mixer) => (5, None),
        What::Card => (6, None),
        What::CardStalls => (7, None),
        What::Hands => (8, None),
        What::Disk => (9, None),
        What::Busy => (10, None),
    }
}

impl Counts {
    pub fn add(&mut self, plan: &Plan) {
        // Since when each deck sounds, and how everything stood just before a player ended.
        let mut since = [None; 2];
        let mut before = None;
        plan.follow(|world, event| {
            for (on, since) in Channel::ALL.into_iter().zip(&mut since) {
                let sounds = world.deck(on).is_some_and(|deck| deck.sounds());
                *since = sounds.then(|| since.unwrap_or(world.now));
            }
            if let Event::Ends(_) = event {
                before = Some((world.clone(), since));
            }
            if let Event::Fails(failure) = event {
                let (kind, on) = kind(failure.what);
                let crash = matches!(failure.what, What::Crash(Who::Player(_)));
                let (world, since) = before.as_ref().filter(|_| crash).map_or((world, since), |(w, s)| (w, *s));
                self.all[kind] += 1;
                for (of, yes) in self.of.iter_mut().zip(moments(plan, world, failure, on, since)) {
                    of[kind] += usize::from(yes);
                }
            }
        });
    }

    pub fn join(&mut self, other: &Counts) {
        for (of, other) in self.of.iter_mut().zip(&other.of) {
            of.iter_mut().zip(other).for_each(|(n, other)| *n += other);
        }
        self.all.iter_mut().zip(&other.all).for_each(|(n, other)| *n += other);
    }

    pub fn text(&self) -> String {
        let line = |name: &str, cells: Vec<String>| {
            let cells: String =
                cells.iter().zip(KINDS).map(|(cell, kind)| format!("  {cell:>0$}", kind.len().max(5))).collect();
            format!("{name:<33}{cells}\n")
        };
        let numbers = |of: &[usize]| of.iter().map(usize::to_string).collect();
        let mut out = line("", KINDS.map(String::from).to_vec());
        out += &line("all of them", numbers(&self.all));
        for (name, of) in MOMENTS.iter().zip(&self.of) {
            out += &line(name, numbers(of));
        }
        out
    }
}

/// Whether it is each of these moments when this fails.
fn moments(
    plan: &Plan,
    world: &World,
    failure: &Failure,
    on: Option<Channel>,
    since: [Option<f64>; 2],
) -> [bool; MOMENTS.len()] {
    let at = failure.at;
    let decks: Vec<Channel> = Channel::ALL.into_iter().filter(|one| on.is_none_or(|on| on == *one)).collect();
    let any = |yes: &dyn Fn(Channel) -> bool| decks.iter().any(|on| yes(*on));
    let deck = |on| world.deck(on);
    let room = |on| world.open(on) && deck(on).is_some_and(|deck| deck.sounds());
    let turned = |from: f64, to: f64, like: &dyn Fn(Control, f32) -> bool| {
        let first = plan.turns.partition_point(|turn| turn.at < at + from);
        plan.turns[first..].iter().take_while(|turn| turn.at <= at + to).any(|turn| like(turn.control, turn.value))
    };
    let both = room(Channel::A) && room(Channel::B);
    let begins = |what: What, before: f64, after: f64| {
        let ends = plan.failures.iter().filter(|f| f.what == what && *f != failure).map(|f| f.at + f.lasts);
        ends.into_iter().any(|end| end - before <= at && at <= end + after)
    };
    // The hand lets go when its player fails, at the very same moment.
    let scratches = |on: Channel| {
        let steps = plan.lives[place(on)].iter().flat_map(|life| &life.steps);
        steps.into_iter().any(
            |step| matches!(step.what, super::Do::Scratch(lasts, ..) if step.at <= at && at <= step.at + lasts + 1e-5),
        )
    };
    let mixer = What::Crash(Who::Mixer);
    let rings = |control, value| matches!(control, Control::Echo(_) | Control::Reverb(_)) && value == 0.0;
    let echo_on = |on| world.knob(Control::Echo(on)) + world.knob(Control::Reverb(on)) > 0.0;
    [
        at < 5.0,
        at > plan.seconds - 5.0,
        any(&|on| deck(on).is_some_and(|deck| at - deck.loaded_at < 1.0)),
        any(&|on| since[place(on)].is_some_and(|since| at - since < 1.0)),
        any(&|on| deck(on).is_some_and(|deck| deck.sounds() && deck.left() < 30.0)),
        any(&|on| room(on) && !both),
        both,
        both && turned(-0.3, 0.3, &|control, _| matches!(control, Control::Low(_))),
        turned(-0.03, 0.0, &|control, _| matches!(control, Control::Slider(_)))
            && turned(0.0, 0.03, &|control, _| matches!(control, Control::Slider(_))),
        turned(-0.05, 0.0, &|control, value| matches!(control, Control::Slider(_)) && value < 0.01),
        any(&|on| deck(on).is_some_and(|deck| deck.sounds() && deck.looping.is_some())),
        any(&|on| {
            deck(on).is_some_and(|deck| deck.sounds() && deck.looping.is_some_and(|l| l.long < deck.gap() * 0.124))
        }),
        any(&scratches),
        any(&|on| !room(on) && world.knob(Control::Cue(on)) > 0.0 && deck(on).is_some_and(|deck| deck.sounds())),
        turned(-1.5, 0.0, &rings)
            || turned(
                -1.5,
                0.0,
                &|control, value| matches!(control, Control::Slider(on) if value < 0.01 && echo_on(on)),
            ),
        plan.failures.iter().any(|f| f != failure && f.at <= at && at < f.at + f.lasts),
        Channel::ALL.into_iter().any(|on| begins(What::Crash(Who::Player(on)), 0.0, 1.0)),
        begins(mixer, 1.0, -1e-6),
        begins(mixer, 0.0, 2.0),
    ]
}

/// Makes these plans on all processors and counts.
pub fn count(plans: usize, make: impl Fn(u64) -> Plan + Sync) -> Counts {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let work = || {
        let mut counts = Counts::default();
        loop {
            let number = next.fetch_add(1, Ordering::Relaxed);
            if number >= plans {
                return counts;
            }
            counts.add(&make(number as u64));
        }
    };
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        let mut all = Counts::default();
        // A thread that panicked says so by itself, and its counts are missing.
        threads.into_iter().filter_map(|thread| thread.join().ok()).for_each(|counts| all.join(&counts));
        all
    })
}
