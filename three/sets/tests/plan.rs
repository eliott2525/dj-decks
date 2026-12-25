//! Rules that every plan must keep, whatever its seed is. They look only at the finished plan.

use deck_sets::plan::count::{KINDS, MOMENTS, count};
use deck_sets::plan::follow::Event;
use deck_sets::plan::world::{World, apart, silences};
use deck_sets::plan::{Do, Failure, Plan, Step, Trouble, What, Who};
use mixer_core::{Channel, Control};
use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

fn end(f: &Failure) -> f64 {
    f.at + f.lasts
}

/// Two failures of the same thing can't overlap: the two players, the mixer with its card, each stick, and so on.
fn same_thing(a: What, b: What) -> bool {
    let thing = |what| match what {
        What::Crash(who) | What::Freeze(who) => format!("{who:?}"),
        What::Cable(on) => format!("{:?}", Who::Player(on)),
        What::Card | What::CardStalls => format!("{:?}", Who::Mixer),
        what => format!("{what:?}"),
    };
    thing(a) == thing(b)
}

/// Everything that is wrong with a plan.
fn wrong(plan: &Plan) -> Vec<String> {
    let mut found = Vec::new();
    in_order(plan, &mut found);
    limits(plan, &mut found);
    buttons(plan, &mut found);
    room(plan, &mut found);
    found
}

fn in_order(plan: &Plan, found: &mut Vec<String>) {
    let mut no = |right: bool, words: String| {
        if !right {
            found.push(words);
        }
    };
    let rises = |mut at: Vec<f64>| {
        at.insert(0, 0.0);
        at.push(plan.seconds);
        at.windows(2).all(|two| two[0] <= two[1])
    };
    no(rises(plan.turns.iter().map(|t| t.at).collect()), "turns aren't in order".into());
    no(rises(plan.failures.iter().map(|f| f.at).collect()), "failures aren't in order".into());
    no(rises(plan.diary.iter().map(|d| d.0).collect()), "the diary isn't in order".into());
    for (on, lives) in Channel::ALL.into_iter().zip(&plan.lives) {
        no(lives.first().is_some_and(|life| life.at == 0.0), format!("{on:?} isn't there at the start"));
        for two in lives.windows(2) {
            no(two[0].until < two[1].at, format!("two lives of {on:?} overlap at {}", two[1].at));
        }
        for life in lives {
            no(life.until - life.at > 0.01, format!("a life of {on:?} at {} is too short", life.at));
            no(life.until <= plan.seconds, "a life is longer than the set".into());
            let mut at = life.at;
            for step in &life.steps {
                no(at <= step.at && step.at < life.until, format!("{step:?} of {on:?} isn't in its place"));
                at = step.at;
            }
            let crash = plan.failures.iter().any(|f| f.what == What::Crash(Who::Player(on)) && f.at == life.until);
            no(crash || life.until == plan.seconds, format!("{on:?} ends at {} for no reason", life.until));
            let again = plan.failures.iter().any(|f| f.what == What::Crash(Who::Player(on)) && end(f) == life.at);
            no(again || life.at == 0.0, format!("{on:?} starts at {} for no reason", life.at));
        }
    }
    for (n, a) in plan.failures.iter().enumerate() {
        no(a.lasts > 0.0 && end(a) <= plan.seconds + 1e-6, format!("{a:?} is longer than the set"));
        for b in &plan.failures[n + 1..] {
            no(!same_thing(a.what, b.what) || end(a) < b.at, format!("{a:?} and {b:?} overlap"));
        }
    }
}

/// The limits of the script of `deck-play`, of its sticks, and of the mixer.
fn limits(plan: &Plan, found: &mut Vec<String>) {
    let mut names = HashSet::new();
    for song in &plan.songs {
        if !names.insert(&song.name) || plan.songs.iter().any(|s| s != song && s.name.contains(&song.name)) {
            found.push(format!("'{}' isn't the only one with this name", song.name));
        }
        if !(270.0..470.0).contains(&song.seconds) || !(80.0..200.0).contains(&song.bpm) || song.first < 0.0 {
            found.push(format!("{song:?} is an odd song"));
        }
    }
    for (on, life) in
        Channel::ALL.into_iter().zip(&plan.lives).flat_map(|(on, lives)| lives.iter().map(move |l| (on, l)))
    {
        let mut loads = HashSet::from([life.first]);
        let mut hands = [life.at; 2];
        for step in &life.steps {
            let beats = |n: f64| (1.0 / 32.0..=64.0).contains(&n);
            let fits = match step.what {
                Do::Load(song) => {
                    loads.insert(song);
                    true
                }
                Do::Tempo(n) => n.abs() <= 8.5,
                Do::Bend(n) => n.abs() <= 16.0,
                Do::Loop(n) => beats(n),
                Do::Jump(n) => beats(n.abs()),
                Do::Scratch(lasts, width, times) | Do::Edge(lasts, width, times) => {
                    let hand = usize::from(matches!(step.what, Do::Edge(..)));
                    let free = hands[hand] <= step.at;
                    hands[hand] = step.at + lasts;
                    free && lasts >= 0.001
                        && step.at + lasts <= life.until + 1e-6
                        && (0.0..=60_000.0).contains(&width)
                        && (0.0..=100.0).contains(&times)
                }
                _ => true,
            };
            if !fits {
                found.push(format!("{on:?} can't do {step:?}"));
            }
        }
        if loads.iter().any(|song| plan.songs[*song].on != on) {
            found.push(format!("{on:?} loads a song from the stick of the other one"));
        }
        if loads.len() > 21 {
            found.push(format!("{on:?} loads {} songs in one life", loads.len()));
        }
    }
    for turn in &plan.turns {
        let (low, _, high) = turn.control.range();
        if !(low..=high).contains(&turn.value) {
            found.push(format!("{turn:?} is outside"));
        }
    }
    // The queue of the mixer has room for 256 moves, and none of them may wait for longer than a second.
    if let Some(many) = plan.turns.windows(256).find(|many| many[255].at - many[0].at < 1.0) {
        found.push(format!("more than 256 turns within a second, at {}", many[0].at));
    }
}

/// No button reaches a program that is gone or stands still, and no song comes from a stick that isn't there.
fn buttons(plan: &Plan, found: &mut Vec<String>) {
    for (on, lives) in Channel::ALL.into_iter().zip(&plan.lives) {
        let of = |what: What| plan.failures.iter().filter(move |f| f.what == what).collect::<Vec<_>>();
        let (still, gone) = (of(What::Freeze(Who::Player(on))), of(What::Stick(on)));
        let during = |of: &[&Failure], at: f64| of.iter().any(|f| f.at <= at && at < end(f));
        for life in lives {
            if during(&gone, life.at) {
                found.push(format!("{on:?} starts at {} without its stick", life.at));
            }
            for step in &life.steps {
                if during(&still, step.at) {
                    found.push(format!("{on:?} stands still and gets {step:?}"));
                }
                if matches!(step.what, Do::Load(_)) && during(&gone, step.at) {
                    found.push(format!("{step:?} on {on:?} without its stick"));
                }
            }
        }
    }
}

/// What the room hears.
fn room(plan: &Plan, found: &mut Vec<String>) {
    let mut silent_since: Option<f64> = Some(0.0);
    let mut apart_since: Option<f64> = None;
    let mut last_look = 0.0;
    let check_silence = |from: f64, to: f64, found: &mut Vec<String>| {
        let lasts = to - from;
        // The beginning, the end, and a sound that is only between two buttons.
        if from == 0.0 && to < 6.0 || to >= plan.seconds - 0.06 && lasts < 12.0 || lasts < 0.02 {
            return;
        }
        let from = if from == 0.0 { plan.failures.first().map_or(0.0, |f| f.at.min(6.0)) } else { from };
        let reason = plan.failures.iter().any(|f| {
            let whole = Channel::ALL.iter().any(|on| silences(f.what, *on)) || matches!(f.what, What::Stick(_));
            // The next one comes while the DJ still waits, or has only just begun again.
            let mut over = end(f);
            while let Some(next) = plan.failures.iter().find(|o| o.at <= over + 6.0 && end(o) > over && o.lasts < 130.0)
            {
                over = end(next);
            }
            // Both players or the mixer were gone, or only one player was left and needed a moment for the next song.
            // Whoever has only one player is silent for up to 2.7 s from song to song, and it can fail within them.
            whole
                && f.at <= from + 2.7
                && (from < f.at + 5.0 || lasts < 4.5)
                && to < over.min(f.at + 200.0).max(from) + 12.0
        });
        if !reason {
            found.push(format!("silence from {from:.2} to {to:.2} for no reason"));
        }
    };
    plan.follow(|world, event| {
        let now = world.now;
        if let Event::Press(on, step) = event
            && matches!(step.what, Do::Load(_))
            && world.in_the_room(on)
        {
            found.push(format!("{step:?} while the room hears {on:?}"));
        }
        last_look = now;
        let heard = Channel::ALL.map(|on| world.in_the_room(on));
        match (heard != [false; 2], silent_since) {
            (true, Some(from)) => {
                check_silence(from, now, found);
                silent_since = None;
            }
            (false, None) => silent_since = Some(now),
            _ => {}
        }
        if let Some(off) = beats_apart(world, heard)
            && off > 0.003
        {
            let since = *apart_since.get_or_insert(now);
            // A deck that stood still is late, until the DJ has heard it and put it right. A player that crashed can be
            // back before anybody has seen it: then it gets a press or two that were meant for the song before.
            let reason = plan.failures.iter().filter(|f| f.at <= since + 0.05).any(|f| match f.what {
                What::Freeze(Who::Player(_)) => {
                    // While the mixer is silent too, nobody can hear it.
                    let silent = plan
                        .failures
                        .iter()
                        .filter(|m| m.at >= f.at && silences(m.what, Channel::A) && silences(m.what, Channel::B));
                    now < silent.fold(end(f) + 25.0, |until, m| if m.at < until { until + m.lasts } else { until })
                }
                What::Crash(Who::Player(_)) => now < f.at + 5.0,
                _ => false,
            });
            if !reason && since < f64::INFINITY {
                found.push(format!("at {now:.2} the beats are {:.1} ms apart", off * 1000.0));
                apart_since = Some(f64::INFINITY);
            }
        } else if apart_since.is_some_and(|since| since < f64::INFINITY) {
            apart_since = None;
        }
    });
    if let Some(from) = silent_since {
        check_silence(from, last_look, found);
    }
}

/// How far the beats are apart, when both songs are in the room with a rhythm of their own.
fn beats_apart(world: &World, heard: [bool; 2]) -> Option<f64> {
    let (Some(a), Some(b)) = (&world.decks[0], &world.decks[1]) else {
        return None;
    };
    let clear = |on: Channel| world.knob(Control::Slider(on)) > 0.1;
    // A loop of less than a beat has no beat, and neither has a hand on the wheel.
    let rhythm = [a, b].iter().all(|d| !d.scratched() && d.looping.is_none_or(|l| l.long > d.gap() * 0.99));
    (heard == [true; 2] && Channel::ALL.into_iter().all(clear) && rhythm).then(|| apart(a, b).abs())
}

/// Makes the plans of all these seeds on all processors, and gives each one to `see`.
fn for_each(seeds: std::ops::Range<u64>, make: impl Fn(u64) -> Plan + Sync, see: impl Fn(u64, Plan) + Sync) {
    let next = AtomicU64::new(seeds.start);
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= seeds.end {
                        return;
                    }
                    see(seed, make(seed));
                }
            });
        }
    });
}

/// `PLAN_SEEDS=10000` looks at others than the usual ones.
fn all_right(seeds: std::ops::Range<u64>, minutes: f64, trouble: impl Fn(u64) -> Trouble + Sync) {
    let more = std::env::var("PLAN_SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    let seeds = seeds.start + more..seeds.end + more;
    let mistakes = Mutex::new(BTreeMap::new());
    for_each(
        seeds,
        |seed| Plan::make(seed, minutes, trouble(seed)),
        |seed, plan| {
            let wrong = wrong(&plan);
            if !wrong.is_empty() {
                mistakes.lock().unwrap().insert(seed, wrong);
            }
        },
    );
    let mistakes = mistakes.into_inner().unwrap();
    let some: Vec<String> = mistakes
        .iter()
        .take(12)
        .map(|(seed, w)| format!("seed {seed}: {}", w[..w.len().min(3)].join("\n    ")))
        .collect();
    assert!(mistakes.is_empty(), "{} plans are wrong ({minutes} minutes)\n{}", mistakes.len(), some.join("\n"));
}

const EVERY_KIND: [What; 13] = [
    What::Crash(Who::Player(Channel::A)),
    What::Crash(Who::Player(Channel::B)),
    What::Crash(Who::Mixer),
    What::Freeze(Who::Player(Channel::A)),
    What::Freeze(Who::Player(Channel::B)),
    What::Freeze(Who::Mixer),
    What::Cable(Channel::B),
    What::Card,
    What::CardStalls,
    What::Hands,
    What::Stick(Channel::A),
    What::Disk,
    What::Busy,
];

#[test]
fn a_set_without_trouble() {
    all_right(0..200, 120.0, |_| Trouble::None);
}

#[test]
fn a_set_in_which_anything_fails() {
    all_right(0..800, 120.0, |seed| Trouble::Random { per_hour: [2.0, 6.0, 20.0, 60.0][seed as usize % 4] });
}

#[test]
fn a_set_of_the_worst_moments() {
    all_right(0..600, 120.0, |_| Trouble::Worst);
}

#[test]
fn a_set_in_which_one_thing_fails_again_and_again() {
    all_right(0..520, 120.0, |seed| Trouble::Only(EVERY_KIND[seed as usize % EVERY_KIND.len()]));
}

#[test]
fn short_sets() {
    let troubles = [Trouble::None, Trouble::Worst, Trouble::Random { per_hour: 60.0 }];
    for (n, minutes) in [0.5, 1.0, 2.0, 3.0, 5.0, 10.0].into_iter().enumerate() {
        all_right(n as u64 * 300..n as u64 * 300 + 300, minutes, |seed| troubles[seed as usize % 3]);
    }
}

#[test]
fn the_same_seed_gives_the_same_plan() {
    let make = |seed| Plan::make(seed, 30.0, Trouble::Worst);
    assert_eq!(make(3), make(3));
    assert_ne!(make(3), make(4));
}

/// The first word of how something is written in Rust: `Slider(A)` is a `Slider`.
fn kind(of: impl std::fmt::Debug) -> String {
    format!("{of:?}").split(['(', ' ']).next().unwrap_or_default().into()
}

#[test]
fn sets_are_varied() {
    let count = Mutex::new(BTreeMap::<String, usize>::new());
    for_each(
        0..100,
        |seed| Plan::make(seed, 120.0, Trouble::Worst),
        |_, plan| {
            let mut count = count.lock().unwrap();
            let mut one = |what: String| *count.entry(what).or_default() += 1;
            plan.lives
                .iter()
                .flatten()
                .flat_map(|life| &life.steps)
                .for_each(|step| one(format!("press {}", kind(step.what))));
            plan.turns.iter().for_each(|turn| one(format!("turn {}", kind(turn.control))));
            plan.failures.iter().for_each(|f| one(format!("moment {}", f.moment)));
            plan.failures.iter().for_each(|f| one(format!("fails {}", kind(f.what))));
            plan.failures.iter().filter(|f| f.lasts > 2160.0).for_each(|_| one("away for 36 minutes".into()));
            plan.failures.iter().filter(|f| f.lasts > 4300.0).for_each(|_| one("away for 72 minutes".into()));
        },
    );
    let count = count.into_inner().unwrap();
    for (what, many) in &count {
        println!("{many:>8}  {what}");
    }
    assert!(count.len() > 60, "only {} kinds", count.len());
    assert!(count.values().all(|many| *many >= 5), "{count:#?}");
}

/// Each kind of failure at each kind of moment, in plans of the worst moments.
#[test]
fn everything_fails_at_every_moment() {
    let worst = count(200, |seed| Plan::make(seed, 120.0, Trouble::Worst));
    println!("{}", worst.text());
    for (moment, of) in MOMENTS.iter().zip(&worst.of) {
        for (kind, many) in KINDS.iter().zip(of) {
            // Until a mixer begins there is none, so nothing of it can fail.
            let never = moment.contains("before a mixer") && (kind.contains("mixer") || kind.contains("card"));
            assert_eq!(*many >= 3, !never, "{many} times {kind}: {moment}");
        }
    }
}

#[test]
fn a_night_has_about_thirty_songs() {
    for_each(
        0..100,
        |seed| Plan::make(seed, 120.0, Trouble::None),
        |seed, plan| {
            let played = plan.diary.iter().filter(|(_, words)| words.starts_with("Blends from")).count() + 1;
            assert!((22..=40).contains(&played), "seed {seed}: {played} songs");
        },
    );
}

/// The rules above must be able to fail.
#[test]
fn planted_mistakes_are_found() {
    let plan = Plan::make(7, 60.0, Trouble::Random { per_hour: 20.0 });
    assert_eq!(wrong(&plan), Vec::<String>::new());
    let says = |change: &dyn Fn(&mut Plan), words: &str| {
        let mut plan = plan.clone();
        change(&mut plan);
        let wrong = wrong(&plan);
        assert!(wrong.iter().any(|w| w.contains(words)), "nobody says '{words}', but {wrong:?}");
    };
    says(&|p| p.turns.swap(100, 900), "turns aren't in order");
    let closed = |p: &mut Plan| {
        let late = p.turns.iter_mut().filter(|t| t.at > 600.0 && t.control == Control::Slider(Channel::B));
        late.for_each(|t| t.value = 0.0);
    };
    says(&closed, "for no reason");
    // The deck of the first song is A or B, and it plays 30 s later.
    let load = |p: &mut Plan| {
        for (n, on) in Channel::ALL.into_iter().enumerate() {
            let song = p.songs.iter().position(|song| song.on == on).unwrap();
            let life = &mut p.lives[n][0];
            let next = life.steps.partition_point(|step| step.at < 30.0);
            life.steps.insert(next, Step { at: 30.0, what: Do::Load(song) });
        }
    };
    says(&load, "while the room hears");
    let strange =
        |p: &mut Plan| p.lives[0][0].steps[0].what = Do::Load(p.songs.iter().position(|s| s.on == Channel::B).unwrap());
    says(&strange, "from the stick of the other one");
    says(&|p| p.lives[1][0].until += 1.0, "for no reason");
    let at = plan.turns[300].at;
    says(&|p| p.turns[300..600].iter_mut().for_each(|t| t.at = at), "more than 256 turns");
    // Whatever is pressed then, the player stands still, or its stick is gone.
    let fails = |what: What| {
        move |p: &mut Plan| p.failures.insert(0, Failure { at: 0.0, lasts: 900.0, what, moment: String::new() })
    };
    says(&fails(What::Freeze(Who::Player(Channel::A))), "stands still and gets");
    says(&fails(What::Stick(Channel::B)), "without its stick");
    says(&|p| p.songs[3].bpm *= 1.0002, "ms apart");
}
