//! Random hands: every rule that always holds, for many scripts. `MIXER_SEEDS=0-20` in the environment says which ones, and
//! `MIXER_THREADS=4` on how many processors. A script that breaks a rule is printed with its seed, as short as possible.

use mixer_bench::faults::{Fault, Faulty};
use mixer_bench::hands::{self, check, scene, seeds, shortest, try_seed};
use mixer_core::{Channel, Mixer};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

#[test]
fn every_rule_holds_whatever_the_hands_do() {
    let seeds = seeds(0..=20);
    let threads = std::env::var("MIXER_THREADS").ok().and_then(|x| x.parse().ok()).unwrap_or(2);
    let (next, faults) = (AtomicU64::new(*seeds.start()), Mutex::new(Vec::new()));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    // Three faults say enough. Each one takes a while to make short.
                    if seed > *seeds.end() || faults.lock().unwrap().len() >= 3 {
                        break;
                    }
                    if let Err(fault) = try_seed(&Mixer::new, seed) {
                        faults.lock().unwrap().push(fault);
                    }
                }
            });
        }
    });
    let faults = faults.into_inner().unwrap();
    println!("random hands: seeds {seeds:?}");
    assert!(faults.is_empty(), "{} scripts break a rule:\n\n{}", faults.len(), faults.join("\n\n"));
}

/// Always the same script for the same seed, and scripts that do something.
#[test]
fn the_scripts_are_repeatable_and_not_empty() {
    let (mut loud, mut moves) = (0, 0);
    for seed in 0..40 {
        let (one, two) = (scene(seed), scene(seed));
        // By their text, because a number that isn't one is never equal to itself.
        assert_eq!(format!("{:?}", one.moves), format!("{:?}", two.moves));
        assert!(one.moves.is_sorted_by_key(|m| m.at));
        moves += one.moves.len();
        loud += usize::from(mixer_bench::leaks::loudest(&one.hear(&Mixer::new).0.room) > 0.01);
    }
    println!("{moves} moves in 40 scripts, {loud} of them are heard in the room");
    assert!(loud >= 30);
}

/// Each fault is found by one of the first scripts, and the good mixer passes with the same one.
#[test]
fn planted_faults_are_found() {
    use Channel::{A, B};
    let faults = [
        Fault::Leak(A, -120.0),
        Fault::Leak(B, -120.0),
        Fault::EchoBeforeSlider(B),
        Fault::SliderStaysOpen(A),
        Fault::CueInRoom,
        Fault::BlendInRoom,
        Fault::PhonesInRoom,
        Fault::Uncued(A),
        Fault::CueAtBlendOne,
        Fault::BlockSize,
        Fault::TooLoud,
        Fault::PassesBadNumbers,
        Fault::BadLight,
    ];
    for fault in faults {
        let make = |rate| Faulty::new(rate, fault);
        let first = (0..40).find(|&seed| {
            let scene = scene(seed);
            check(&make, &scene, seed).is_err() && check(&Mixer::new, &scene, seed).is_ok()
        });
        println!("{fault:?}: found with seed {first:?}");
        assert!(first.is_some(), "{fault:?} wasn't found by 40 scripts");
    }
}

/// A script gets shorter and still shows the fault. To be too loud, a sound must come in and two volumes must be open.
#[test]
fn a_script_is_made_short() {
    let make = |rate| Faulty::new(rate, Fault::TooLoud);
    let too_loud = |s: &hands::Scene| hands::good_numbers("", &s.hear(&make).0.room).is_err();
    let long = (0..40).map(scene).find(|s| too_loud(s) && s.moves.len() > 60).expect("a long script that is too loud");
    let short = shortest(&long, 100, too_loud);
    println!("{} moves became {}: {:?}", long.moves.len(), short.moves.len(), short.moves);
    assert!(too_loud(&short) && short.moves.len() <= 8);
}
