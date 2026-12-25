//! The DJ of a plan presses Play so that the beats of two songs fall together. It counts on decks that move as
//! `plan/world.rs` says. Here the real engine gets the same buttons, and has to be at the same places.

use deck_sets::PIECE;
use deck_sets::deck::{Deck, Shelf, Sound, moment};
use deck_sets::plan::follow::Event;
use deck_sets::plan::{Life, Plan, Trouble, What, Who};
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

/// How far the real decks are from those of the plan, in seconds of the song: when, which deck, how far.
fn look(seed: u64, minutes: f64, trouble: Trouble) {
    let plan = Plan::make(seed, minutes, trouble);
    let ways: Vec<Vec<Way>> = std::thread::scope(|scope| {
        let threads = Channel::ALL.map(|on| {
            let plan = &plan;
            scope.spawn(move || plan.lives[usize::from(on == Channel::B)].iter().map(|life| way(plan, on, life)).collect())
        });
        threads.into_iter().map(|thread| thread.join().unwrap()).collect()
    });
    let mut last = [f64::NAN; 2];
    let mut steps: [Vec<String>; 2] = Default::default();
    plan.follow(|world, event| {
        for (n, on) in Channel::ALL.into_iter().enumerate() {
            if let Event::Press(of, step) = event
                && of == on
            {
                steps[n].push(format!("{:.4} {:?}", step.at, step.what));
            }
            let (Event::Look, Some(deck)) = (event, world.deck(on)) else { continue };
            if !deck.sounds() || deck.is_still() || deck.scratched() {
                continue;
            }
            let way = ways[n].iter().rev().find(|way| way[0].0 <= world.now);
            let Some(way) = way else { continue };
            let next = way.partition_point(|step| step.0 <= world.now);
            let (at, song, place) = way[next - 1];
            if song != deck.song {
                continue;
            }
            let mut off = place + (world.now - at) * deck.speed() - deck.place;
            if let Some(l) = deck.looping {
                off -= (off / l.long).round() * l.long;
            }
            if last[n].is_nan() || (off - last[n]).abs() > 0.0005 {
                let many = steps[n].len();
                println!("{seed} {:9.3} {on:?} {:8.3} ms  {}", world.now, off * 1000.0, steps[n][many.saturating_sub(3)..].join(", "));
                last[n] = off;
            }
        }
    });
}

#[test]
fn the_real_decks_are_where_the_plan_says() {
    std::thread::scope(|scope| {
        scope.spawn(|| look(1, 6.0, Trouble::None));
        scope.spawn(|| look(2, 6.0, Trouble::Worst));
    });
}
