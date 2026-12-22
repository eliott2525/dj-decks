//! Checks the second exam for key lock itself. It is only fair when a perfect sound passes every line, and only useful
//! when each planted fault fails on its own line. `key_lock_exam --check` does the same with all songs of a seed.

use deck_bench::measure::stretch::second::faults::{FAULTS, HARMLESS};
use deck_bench::measure::stretch::second::{LINES, Observation, PARTS, Prepared, Seen, Zone, cases, line, score};
use std::sync::Mutex;

/// The small exam of a seed, with a few songs at a time. Each number says which sound it comes from.
fn listen(seed: u64, sounds: impl Fn(&Prepared) -> Vec<(usize, Vec<Observation>)> + Sync) -> Vec<(usize, Observation)> {
    let cases = Mutex::new(cases(seed, true));
    let found = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let case = cases.lock().unwrap().pop();
                    let Some(case) = case else { break };
                    let heard = sounds(&case.prepare());
                    let heard = heard.into_iter().flat_map(|(which, all)| all.into_iter().map(move |o| (which, o)));
                    found.lock().unwrap().extend(heard);
                }
            });
        }
    });
    found.into_inner().unwrap()
}

fn seen(found: &[(usize, Observation)], which: usize) -> Vec<Seen> {
    let mut all = Vec::new();
    for line in 0..LINES.len() {
        for zone in Zone::ALL {
            let of = found.iter().filter(|(w, o)| *w == which && o.line == line && o.zone == zone);
            all.extend(Seen::new(line, zone, &of.map(|(_, o)| o.value).collect::<Vec<_>>()));
        }
    }
    all
}

#[test]
fn a_perfect_sound_passes_every_line() {
    let found = listen(11, |prepared| {
        [false, true]
            .into_iter()
            .map(|long| (usize::from(long), prepared.listen(&prepared.perfect(&prepared.song, long), false)))
            .collect()
    });
    for which in [0, 1] {
        let seen = seen(&found, which);
        for seen in &seen {
            assert!(seen.passes(), "{}: {}", LINES[seen.line].name, seen.value);
        }
        // Everything but time and memory was heard, and there is enough of it for a sure number.
        for (i, line) in LINES.iter().enumerate().filter(|(_, line)| line.part + 1 < PARTS.len()) {
            let count: usize = seen.iter().filter(|s| s.line == i).map(|s| s.count).sum();
            let once = line.name.ends_with("peak") || line.name.ends_with("perfect");
            assert!(count >= if once { 3 } else { 20 }, "{} has only {count} numbers", line.name);
        }
        assert!(score(&seen).1 < 0.01);
    }
}

#[test]
fn a_change_that_nobody_hears_passes_too() {
    let found = listen(13, |prepared| {
        let changed = HARMLESS.iter().map(|(_, how)| prepared.listen(&how.plant(prepared), false));
        changed.enumerate().collect()
    });
    for (i, (what, _)) in HARMLESS.iter().enumerate() {
        for seen in seen(&found, i) {
            assert!(seen.passes(), "{what}: {} is {}", LINES[seen.line].name, seen.value);
        }
    }
}

#[test]
fn each_planted_fault_fails_on_its_line() {
    let found = listen(12, |prepared| {
        let mine = FAULTS.iter().enumerate().filter(|(_, fault)| fault.part == prepared.case.part);
        mine.map(|(i, fault)| (i, prepared.listen(&fault.how.plant(prepared), false))).collect()
    });
    for (i, fault) in FAULTS.iter().enumerate() {
        let seen = seen(&found, i);
        let there: Vec<_> = seen.iter().filter(|seen| seen.line == line(fault.line)).collect();
        assert!(!there.is_empty() && there.iter().all(|seen| !seen.passes()), "{}: {there:?}", fault.what);
        for other in seen.iter().filter(|seen| !seen.passes()) {
            let name = LINES[other.line].name;
            assert!(name == fault.line || fault.also.contains(&name), "{} fails at {name}: {other:?}", fault.what);
        }
    }
}

/// A fault must also be read as large as it is. If not, a small one could cost as much as a large one.
#[test]
fn a_held_chord_that_is_12_cents_off_reads_as_12() {
    let mine = |prepared: &Prepared| {
        let pads = FAULTS.iter().filter(|fault| fault.part == prepared.case.part && fault.line.contains("pads"));
        pads.filter(|fault| fault.what.contains("12 cents") && fault.line.ends_with("out of tune"))
            .map(|fault| (line(fault.line), prepared.listen(&fault.how.plant(prepared), false)))
            .collect()
    };
    let found = listen(12, mine);
    for name in ["pads", "pads over soft kicks", "mono pads", "mono pads over soft kicks"] {
        let line = line(&format!("{name}: out of tune"));
        for seen in seen(&found, line).iter().filter(|seen| seen.line == line) {
            assert!((seen.value - 12.0).abs() < 1.0, "{name}: {} cents", seen.value);
        }
    }
}

#[test]
fn a_seed_always_gives_the_same_exam_and_another_seed_gives_another() {
    assert_eq!(cases(5, false), cases(5, false));
    let track = |seed: u64, which: usize| cases(seed, true)[which].prepare().track;
    assert!(track(5, 0) == track(5, 0) && track(5, 0) != track(6, 0));
    for seed in 0..50 {
        let all = cases(seed, false);
        assert!(all.iter().filter_map(|case| case.percent).all(|percent| percent.abs() <= 16.0));
        assert!(all.iter().any(|case| case.percent.is_none()));
    }
}

#[test]
fn the_table_is_complete() {
    assert_eq!(PARTS.iter().map(|(_, weight)| weight).sum::<f64>(), 100.0);
    for line in LINES {
        assert!(line.bad > line.limit && line.part < PARTS.len() && !line.why.is_empty(), "{}", line.name);
    }
    // A line that nobody can fail would only make everybody look better.
    for (i, line) in LINES.iter().enumerate().filter(|(_, line)| line.part + 1 < PARTS.len()) {
        assert!(FAULTS.iter().any(|fault| fault.line == line.name), "no fault is planted for {}", LINES[i].name);
    }
}

/// The rule for one number out of many, with numbers that are known.
#[test]
fn a_line_takes_the_right_number_out_of_many() {
    let hundred: Vec<f64> = (1..=100).map(|n| if n % 2 == 0 { f64::from(n) } else { -f64::from(n) }).collect();
    let value = |name: &str, values: &[f64]| Seen::new(line(name), Zone::Near, values).map(|seen| seen.value);
    assert_eq!(value("close: attacks off their time", &hundred), Some(95.0));
    assert_eq!(value("close: attacks louder or softer", &hundred), Some(90.0));
    assert_eq!(value("close: attacks lost", &[0.0, 1.0, 0.0, 0.0]), Some(25.0));
    assert_eq!(value("loud mix: highest peak", &[-3.0, -1.0]), Some(-1.0));
    assert_eq!(value("loud mix: highest peak", &[]), None);
    // Too much is as wrong as too little.
    assert_eq!(value("dense mix: kicks rise, 60 to 120 Hz", &[-4.0, 1.0, -3.0]), Some(3.0));
    assert_eq!(value("dense mix: one kick louder or softer", &[-4.0, 1.0, 3.0]), Some(4.0));
}
