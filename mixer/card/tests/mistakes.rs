//! Every mistake of `mistakes.rs` is made on a pretended card, in calculated time.

use mixer_card::checks::{Bench, Id, Plan, Report, Verdict};
use mixer_card::desk::Calculated;
use mixer_card::guard::LIMIT;
use mixer_card::log::Log;
use mixer_card::mistakes::{ALL, Mistake};
use mixer_card::person::Does;
use mixer_card::pretend::{PretendCard, PretendPerson, State};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

struct Run {
    report: Report,
    state: State,
    asked: Vec<Does>,
}

/// A shorter plan than for a real card: here a second isn't a second.
fn quick(checks: Vec<Id>) -> Plan {
    Plan { checks, alone: 5.0, pulls: 1 }
}

fn run(plan: Plan, mistake: Option<Mistake>, person: impl Fn(&mut PretendPerson)) -> Run {
    let (card, table) = PretendCard::new(128, 3);
    let mut who = PretendPerson::new(table.clone(), mistake);
    person(&mut who);
    let mut log = Log::new(Box::new(std::io::sink()));
    let mut desk = Calculated::new(Box::new(card), Arc::default());
    let report = Bench::new(&mut desk, &mut who, &mut log, None).run(&plan);
    drop(desk);
    let state = table.lock().unwrap().clone();
    // Whatever is wrong, nothing loud ever got to the card, and no step was larger than that of the note and of the pattern.
    assert!(state.loudest <= LIMIT, "{} reached the card", state.loudest);
    assert!(state.step <= LIMIT + 1e-6, "a step of {}", state.step);
    Run { report, state, asked: who.asked }
}

fn blind(p: &mut PretendPerson) {
    p.looks = false;
}

/// Runs many of them side by side. `CARD_PART=0/4` takes every fourth one, for a machine that has no minutes to spare.
fn side_by_side(jobs: usize, job: impl Fn(usize) + Sync) {
    let part = std::env::var("CARD_PART").ok();
    let part = part.as_deref().and_then(|p| p.split_once('/')).map(|(k, n)| (k.parse().unwrap(), n.parse().unwrap()));
    let (first, step): (usize, usize) = part.unwrap_or((0, 1));
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let i = first + step * next.fetch_add(1, Ordering::Relaxed)
                    && i < jobs
                {
                    job(i);
                }
            });
        }
    });
}

#[test]
fn a_card_that_is_right_passes_every_check_and_its_map_is_right() {
    let it = run(Plan::short(Id::everything()), None, |_| ());
    assert!(it.report.all_yes(), "{:#?}", it.report.results);
    let map: Vec<_> = it.report.map.iter().map(|r| (r.socket, r.is)).collect();
    let expected = [
        ("PLAYBACK OUTPUTS B, left", "output 3: headphones, left"),
        ("PLAYBACK OUTPUTS B, right", "output 4: headphones, right"),
        ("PHONES, left", "output 3: headphones, left"),
        ("PHONES, right", "output 4: headphones, right"),
        ("INPUT 1", "player A, left"),
        ("INPUT 2", "player A, right"),
        ("INPUT 3", "player B, left"),
        ("INPUT 4", "player B, right"),
        ("PLAYBACK OUTPUTS A, left", "output 1: room, left"),
        ("PLAYBACK OUTPUTS A, right", "output 2: room, right"),
    ];
    assert_eq!(map, expected);
    assert!((it.report.map[8].level + 37.0).abs() < 0.1, "{:?}", it.report.map[8]);
    // Two blocks of 128 wait in the card, and its pretended converters take 60 frames.
    assert_eq!(it.report.delay, Some(2 * 128 + 60));
    // Only the short noise jumps, by twice its level. Every note and every end is smooth.
    assert!(it.state.step > LIMIT * 0.9);
}

#[test]
fn every_mistake_is_found_by_the_checks_that_the_list_names_and_by_no_other() {
    let wrong = Mutex::new(vec![]);
    let checks = Id::ALL.len();
    side_by_side(ALL.len() * checks, |n| {
        let (mistake, id) = (ALL[n / checks], Id::ALL[n % checks]);
        let it = run(quick(vec![id]), Some(mistake), blind);
        let found = it.report.no().is_some();
        if found != mistake.found.contains(&id)
            || !matches!(it.report.results[..], [(_, Verdict::Yes | Verdict::No { .. })])
        {
            let line = format!("{}: check {} says {:?}", mistake.name, id.name(), it.report.results);
            println!("{line}");
            wrong.lock().unwrap().push(line);
        }
    });
    let mut wrong = wrong.into_inner().unwrap();
    wrong.sort();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn what_no_program_can_find_passes_when_nobody_looks_and_is_found_when_somebody_does() {
    let only_eyes: Vec<_> = ALL.iter().filter(|m| m.found.is_empty()).collect();
    assert_eq!(only_eyes.len(), 5);
    side_by_side(only_eyes.len(), |n| {
        let mistake = *only_eyes[n];
        let it = run(quick(Id::everything()), Some(mistake), blind);
        assert!(it.report.all_yes(), "{}: a program can find it after all: {:?}", mistake.name, it.report.no());
    });
    for mistake in ALL {
        if let Some(seen) = mistake.seen {
            let it = run(quick(vec![seen]), Some(*mistake), |_| ());
            assert_eq!(it.report.no().map(|n| n.0), Some(seen), "{}", mistake.name);
        }
    }
}

#[test]
fn after_the_first_no_nothing_is_played_any_more() {
    let wrong = ALL.iter().find(|m| m.name == "MIX also reaches the sockets of the room").unwrap();
    let it = run(quick(Id::everything()), Some(*wrong), blind);
    assert_eq!(it.report.no().map(|n| n.0), Some(Id::Leak));
    assert_eq!(it.report.results.len(), 7);
    assert!(
        matches!(it.asked.last(), Some(Does::TurnMix { again: false })),
        "it asked for more: {:?}",
        it.asked.last()
    );
}

#[test]
fn the_table_for_a_person_says_the_same() {
    let page = include_str!("../README.md");
    let lines: Vec<_> = ALL.iter().map(Mistake::line).collect();
    assert!(page.contains(&lines.join("\n")), "README.md should have:\n{}", lines.join("\n"));
}
