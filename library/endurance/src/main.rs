//! Longer nights than the tests have. `../README.md` says what they show.

mod pulled;

use decks_endurance::night::{Plan, night};
use decks_endurance::real::real;
use std::process::ExitCode;

const HELP: &str = "\
decks-endurance night seed=1 nights=1 changes=500 longest=120   on a pretend clock, against a deck without a stick
decks-endurance real seed=1 seconds=600 longest=120             on the real clock, without a sound card
decks-endurance pulled format=fat32|exfat seed=1 rounds=60      with a disk that gives errors, only on GitHub, as root";

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let number = |name: &str, usual: u64| {
        let word = words.iter().find_map(|word| word.strip_prefix(name)?.strip_prefix('='));
        word.map_or(usual, |word| word.parse().unwrap_or_else(|_| panic!("{name} isn't a whole number: {word}")))
    };
    let (seed, longest) = (number("seed", 1), number("longest", 120) as f64);
    let done = match words.first().map(String::as_str) {
        Some("night") => (0..number("nights", 1)).try_for_each(|more| {
            let changes = number("changes", 500) as usize;
            night(&Plan { seed: seed + more, changes, longest, fault: None }).map(|report| println!("{report}"))
        }),
        Some("real") => real(seed, number("seconds", 600) as f64, longest).map(|report| println!("{report}")),
        Some("pulled") => {
            let format = words.iter().find_map(|word| word.strip_prefix("format=")).unwrap_or("fat32");
            pulled::pulled(format, seed, number("rounds", 60)).map(|report| println!("{report}"))
        }
        _ => Err(HELP.into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
