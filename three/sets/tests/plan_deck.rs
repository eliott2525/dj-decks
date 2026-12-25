//! The DJ of a plan presses Play so that the beats of two songs fall together. It counts on decks that move as
//! `plan/world.rs` says. Here the real engine gets the same buttons, and has to be at the same places.

use deck_sets::PIECE;
use deck_sets::deck::{Deck, Shelf, Sound, moment};
use deck_sets::plan::follow::Event;
use deck_sets::plan::{Do, Life, Plan, Step, Trouble, What, Who};
use mixer_core::{Channel, SILENCE};

/// Where the real deck is after each piece: when, in seconds of the set, and where in which song.
type Way = Vec<(f64, usize, f64)>;

fn way(plan: &Plan, on: Channel, life: &Life) -> Way {
    let mut deck = Deck::new(life, Shelf::new(&plan.songs));
    let still: Vec<_> = (plan.failures.iter())
        .filter(|f| f.what == What::Freeze(Who::Player(on)))
        .map(|f| (f.at - life.at, f.at + f.lasts - life.at))
        .collect();
    let mut out = [SILENCE; PIECE];
    let mut way = Way::new();
    let mut made = 0;
    loop {
        // A piece begins when the one before is over, or when the program goes on after it stood still.
        let begins = moment(made + deck.status().left_out);
        let at = begins as f64 / 1e9;
        let goes_on = still.iter().find(|(from, to)| *from <= at && at < *to).map(|(_, to)| *to);
        if goes_on.unwrap_or(at) + life.at >= life.until {
            return way;
        }
        deck.piece(goes_on.map_or(begins, |to| (to * 1e9) as u64), &mut out);
        made += PIECE as u64;
        let status = deck.status();
        assert_eq!(status.missing, 0);
        if let Some(song) = status.song {
            way.push((life.at + moment(made + status.left_out) as f64 / 1e9, song, status.place));
        }
    }
}

/// A press counts so much later than it is pressed, on both decks (rule 2 of `engine/SPEC.md`).
const LATER: f64 = 0.0064;

/// Where the decks that get the buttons of `real` are not where `plan` says, some moments after each press.
fn wrong(plan: &Plan, real: &Plan) -> Vec<String> {
    let seed = plan.seed;
    let ways: Vec<Vec<Way>> = std::thread::scope(|scope| {
        let threads = Channel::ALL.map(|on| {
            scope.spawn(move || {
                real.lives[usize::from(on == Channel::B)].iter().map(|life| way(real, on, life)).collect()
            })
        });
        threads.into_iter().map(|thread| thread.join().unwrap()).collect()
    });
    let mut wrong = Vec::new();
    let mut looked = 0;
    // The last presses of each deck, and until when it is busy with them.
    let mut last: [Vec<Step>; 2] = Default::default();
    let mut busy = [0.0; 2];
    let mut before = [0.0_f64; 2];
    plan.follow(|world, event| {
        for (n, on) in Channel::ALL.into_iter().enumerate() {
            match event {
                Event::Press(of, step) if of == on => {
                    last[n].push(*step);
                    let lasts = if let Do::Scratch(lasts, ..) | Do::Edge(lasts, ..) = step.what { lasts } else { 0.0 };
                    busy[n] = step.at + lasts + 0.15;
                }
                Event::Fails(f) if f.what == What::Freeze(Who::Player(on)) => busy[n] = f.at + f.lasts + 0.1,
                Event::Begins(of) if of == on => before[n] = 0.0,
                _ => {}
            }
            let (Event::Look, Some(deck)) = (event, world.deck(on)) else { continue };
            if !deck.sounds() || world.now < busy[n] {
                continue;
            }
            let Some(way) = ways[n].iter().rev().find(|way| way[0].0 <= world.now) else { continue };
            let (at, song, place) = way[way.partition_point(|step| step.0 <= world.now) - 1];
            assert_eq!(song, deck.song, "seed {seed}: another song at {}", world.now);
            let mut off = place + (world.now - at + LATER) * deck.speed() - deck.place;
            if let Some(l) = deck.looping {
                off -= (off / l.long).round() * l.long;
            }
            looked += 1;
            // Without slip, a deck goes on from where the hand lets go, and it takes some milliseconds to follow a hand. That
            // stays until the DJ goes back to the cue point.
            let back = last[n].iter().rposition(|step| matches!(step.what, Do::CueDown | Do::Load(_))).unwrap_or(0);
            let hand = last[n][back..].iter().any(|step| matches!(step.what, Do::Scratch(..)));
            let most = if hand { 0.0035 } else { 0.0015 };
            if off.abs() > most && (off - before[n]).abs() > 0.0005 {
                let steps = &last[n][last[n].len().saturating_sub(4)..];
                wrong.push(format!("seed {seed}: {on:?} is {:.2} ms off at {:.3}, {steps:?}", off * 1000.0, world.now));
                before[n] = off;
            }
        }
    });
    assert!(looked > 5000, "seed {seed}: only {looked} looks");
    wrong
}

/// Four sets of ten minutes, side by side. `PLAN_SEEDS=100` plays others.
#[test]
fn the_real_decks_are_where_the_plan_says() {
    let sets = [
        Trouble::None,
        Trouble::Worst,
        Trouble::Random { per_hour: 60.0 },
        Trouble::Only(What::Freeze(Who::Player(Channel::A))),
    ];
    let more: u64 = std::env::var("PLAN_SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let sets = sets.into_iter().zip(1..).map(|(trouble, seed)| {
            scope.spawn(move || {
                let plan = Plan::make(seed + more, 10.0, trouble);
                wrong(&plan, &plan)
            })
        });
        let sets: Vec<_> = sets.collect();
        sets.into_iter().flat_map(|set| set.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{} times\n{}", wrong.len(), wrong[..wrong.len().min(20)].join("\n"));
}

/// A single press that comes 5 ms late is seen.
#[test]
fn a_late_press_is_seen() {
    let plan = Plan::make(1, 4.0, Trouble::None);
    let mut real = plan.clone();
    let play = real.lives.iter_mut().flat_map(|lives| &mut lives[0].steps).find(|step| step.what == Do::Play);
    play.unwrap().at += 0.005;
    let wrong = wrong(&plan, &real);
    assert!(wrong.first().is_some_and(|w| w.contains("A is -4.98 ms off")), "{wrong:?}");
}
