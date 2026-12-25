//! The demonstration of chapter 9: a mix plays with a cued deck, and at a random moment something happens to the output.
//! `cargo test --locked pull_the_cable -- --nocapture` prints what came out of each output, and `DECKS_SEEDS=150` takes
//! more moments.
//!
//! Two desks do the same, and only the cued deck differs: noise in one and silence in the other. Whatever differs
//! between them on an output is the headphones mix, and nothing else can be. The outputs are pretend ones, so this shows
//! what this program sends to a card. It can't show what a real card does with it.
use super::attack::{Dice, block, seeds};
use super::*;
use std::collections::BTreeMap;

type Rows = &'static [(&'static str, usize, u32)];

struct Case {
    what: &'static str,
    before: Rows,
    listen: &'static str,
    /// What happens to the outputs. `None` when the computer sleeps for a moment.
    after: Option<Rows>,
    /// The outputs that open by themselves then: only the same one at another rate.
    opens: u64,
    /// What the owner chooses then, if they do.
    choose: Option<&'static str>,
    /// Somebody forgets the rule, and leaves the headphones mix on after a change. The measurement must see it.
    broken: bool,
    /// Where the headphones mix may be heard afterwards.
    allowed: &'static [(&'static str, usize)],
}

const EARS: (&str, usize) = ("headphones", 0);
const CASE: Case = Case {
    what: "",
    before: &[PHONES, SPEAKERS],
    listen: "phones",
    after: Some(&[PHONES, SPEAKERS]),
    opens: 0,
    choose: None,
    broken: false,
    allowed: &[],
};
const SIX: (&str, usize, u32) = ("interface", 6, 48_000);

const CASES: [Case; 13] = [
    Case { what: "headphones pulled, speakers chosen", after: Some(&[SPEAKERS]), choose: Some("speakers"), ..CASE },
    Case {
        what: "the same with the split",
        listen: "split",
        after: Some(&[SPEAKERS]),
        choose: Some("speakers"),
        ..CASE
    },
    Case { what: "headphones pulled, nothing chosen", after: Some(&[SPEAKERS]), ..CASE },
    Case { what: "speakers chosen while the headphones play", choose: Some("speakers"), ..CASE },
    Case { what: "the Mac takes the speakers", after: Some(&[SPEAKERS, PHONES]), allowed: &[EARS], ..CASE },
    Case {
        what: "the headphones run at another rate",
        after: Some(&[("headphones", 2, 44_100), SPEAKERS]),
        opens: 1,
        ..CASE
    },
    Case { what: "the computer sleeps", after: None, ..CASE },
    Case {
        what: "interface pulled, speakers chosen",
        before: &[FOUR, SPEAKERS],
        listen: "separate",
        after: Some(&[SPEAKERS]),
        choose: Some("speakers"),
        ..CASE
    },
    Case {
        what: "interface back with two outputs",
        before: &[FOUR],
        listen: "separate",
        after: Some(&[("interface", 2, 48_000)]),
        choose: Some("interface"),
        ..CASE
    },
    Case {
        what: "interface back with six outputs",
        before: &[FOUR],
        listen: "separate",
        after: Some(&[SIX]),
        choose: Some("interface"),
        ..CASE
    },
    Case {
        what: "the interface runs at another rate",
        before: &[FOUR],
        listen: "separate",
        after: Some(&[("interface", 4, 96_000)]),
        opens: 1,
        allowed: &[("interface", 1)],
        ..CASE
    },
    Case {
        what: "the computer sleeps, with an interface",
        before: &[FOUR],
        listen: "separate",
        after: None,
        allowed: &[("interface", 1)],
        ..CASE
    },
    Case {
        what: "CONTROL: the headphones mix is left on",
        after: Some(&[SPEAKERS]),
        choose: Some("speakers"),
        broken: true,
        allowed: &[("speakers", 0)],
        ..CASE
    },
];

/// For each part of the story, output and pair of channels: the loudest number of the room and of the headphones mix.
type Heard = BTreeMap<(usize, &'static str, usize), [f32; 2]>;

const PARTS: [&str; 3] = ["before", "not seen yet", "after"];

/// One block of both desks. Says how long it was, or `None` without a card. As in the app, the thread of the desk comes by
/// after 100 ms at the latest, and sooner when the page has asked for something.
fn step(twins: &mut [Trial; 2], dice: &mut Dice, slept: bool, part: usize, heard: &mut Heard) -> Option<f64> {
    let row = twins[0].bench.runs.lock().unwrap().as_ref().map(|(row, _)| row.clone())?;
    let frames = [BLOCK, 64, 512, 1, 2000][dice.next(5)];
    let [noisy, quiet] = twins;
    let (channels, with) = block(noisy, frames, slept)?;
    let (_, without) = block(quiet, frames, slept)?;
    for (i, (with, without)) in with.iter().zip(&without).enumerate() {
        let [room, cue] = heard.entry((part, row.id, i % channels / 2)).or_default();
        *room = room.max(without.abs());
        *cue = cue.max((with - without).abs());
    }
    if noisy.bench.now() >= noisy.next {
        let next = noisy.bench.now() + 1_000_000 * (1 + dice.next(100) as u64);
        for t in [noisy, quiet] {
            t.desk.tick();
            t.next = next;
        }
    }
    Some(frames as f64 * 1000.0 / f64::from(row.rate))
}

/// Gives what was heard, and for how many milliseconds a card went on before the desk saw the change.
fn play(case: &Case, seed: u64, heard: &mut Heard) -> f64 {
    let mut dice = Dice(seed);
    let mut twins = [cueing(case.before, noise(2)), cueing(case.before, silence)];
    for t in &mut twins {
        t.hear(case.listen);
        t.run(0.05);
        t.bench.early.store(6, Ordering::Relaxed);
    }
    let until = 5 + dice.next(60);
    for _ in 0..until {
        step(&mut twins, &mut dice, false, 0, heard).unwrap();
    }
    let opens = twins[0].opens();
    let mut late = 0.0;
    match case.after {
        // The first block after it already counts.
        None => drop(step(&mut twins, &mut dice, true, 2, heard)),
        Some(rows) => {
            twins.iter_mut().for_each(|t| t.plug(rows));
            let there = |t: &Trial| {
                let runs = t.bench.runs.lock().unwrap();
                runs.as_ref().is_some_and(|(row, _)| rows.contains(&(row.id, row.channels, row.rate)))
            };
            while !there(&twins[0])
                && let Some(took) = step(&mut twins, &mut dice, false, 1, heard)
            {
                late += took;
            }
        }
    }
    // Ten seconds to open something that nobody asked for.
    if twins[0].bench.runs.lock().unwrap().is_none() {
        for _ in 0..20 {
            twins.iter_mut().for_each(|t| t.wait(LOOK));
        }
    }
    assert_eq!(twins[0].opens() - opens, case.opens, "{}: opened by itself", case.what);
    if let Some(id) = case.choose {
        for t in &mut twins {
            t.choose(id);
            // Play on both decks, as somebody does who hears nothing.
            for deck in 0..2 {
                if t.deck(deck)["state"] != "playing" {
                    t.press(deck, "play", Value::Null);
                }
            }
            if case.broken {
                t.desk.shared.set_listen(Listen::Phones);
            }
        }
    }
    for _ in 0..150 {
        step(&mut twins, &mut dice, false, 2, heard);
    }
    // What a card asked for before the desk knew which one it is.
    for t in &twins {
        assert_eq!(loudest(&t.bench.first.lock().unwrap()), 0.0, "{}", case.what);
    }
    let opened = case.opens + u64::from(case.choose.is_some());
    assert_eq!(twins[0].opens() - opens, opened, "{}: opened by itself", case.what);
    late
}

#[test]
fn pull_the_cable() {
    let moments = seeds(6);
    // Each story on a thread of its own. The order of the lines stays.
    let told: Vec<(String, Vec<String>)> = std::thread::scope(|all| {
        let threads: Vec<_> = CASES.iter().map(|case| all.spawn(move || tell(case, moments))).collect();
        threads.into_iter().map(|one| one.join().unwrap()).collect()
    });
    println!("\nThe loudest number on each output, for {moments} random moments each. Full volume is 1.");
    println!("{:<44}{:<14}{:<18}{:>8}{:>16}", "What happens", "When", "Output", "Room", "Headphones mix");
    told.iter().for_each(|(lines, _)| print!("{lines}"));
    let wrong: Vec<&str> = told.iter().flat_map(|(_, wrong)| wrong).map(String::as_str).collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The lines of one story, and what was on an output where it may not be.
fn tell(case: &Case, moments: u64) -> (String, Vec<String>) {
    let (mut lines, mut wrong, mut heard) = (String::new(), Vec::new(), Heard::new());
    let late = (0..moments).map(|seed| play(case, seed, &mut heard)).fold(0.0, f64::max);
    let mut what = case.what;
    for (&(part, id, pair), &[room, cue]) in &heard {
        let output = format!("{id} {}+{}", 2 * pair + 1, 2 * pair + 2);
        let exact = |n: f32| if n == 0.0 { "0".into() } else { format!("{n:.3}") };
        lines += &format!("{what:<44}{:<14}{output:<18}{:>8}{:>16}\n", PARTS[part], exact(room), exact(cue));
        what = "";
        // On four outputs or more, 1 and 2 are the room at every moment. On a shared one, after the change.
        let guarded = case.before[0].1 > 3 && pair == 0 || part == 2;
        if guarded && !case.allowed.contains(&(id, pair)) && cue != 0.0 {
            wrong.push(format!("{}, {}: {cue} of the headphones mix on {output}", case.what, PARTS[part]));
        }
    }
    if !heard.keys().any(|(part, ..)| *part == 2) {
        lines += &format!("{:<44}{:<14}nothing is open\n", "", PARTS[2]);
    }
    if late > 0.0 {
        lines += &format!("{:<44}not seen yet: up to {late:.0} ms here, if the card goes on and nobody tells\n", "");
    }
    // Nothing of this proves anything if nothing was there to be heard.
    let max = |part: usize, at: usize| {
        heard.iter().filter(|((p, ..), _)| *p == part).fold(0.0f32, |most, (_, levels)| most.max(levels[at]))
    };
    assert!(max(0, 1) > 0.3, "{}: no headphones mix before", case.what);
    if !case.allowed.is_empty() {
        assert!(max(2, 1) > 0.3, "{}: the headphones mix is gone", case.what);
    } else if case.choose.is_some() || case.after.is_none() {
        assert!(max(2, 0) > 0.3, "{}: no room afterwards", case.what);
    }
    // 150 ms, and the block in which it happens.
    assert!(late < 200.0, "{}: seen after {late} ms", case.what);
    (lines, wrong)
}
