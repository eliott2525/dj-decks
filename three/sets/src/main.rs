//! `sets` plans, plays and judges sets of two hours. The first word says what it does.

use deck_sets::same::{Player, wild};
use std::path::PathBuf;
use std::process::ExitCode;

/// The value after `name=`.
fn value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().find_map(|arg| arg.strip_prefix(name)?.strip_prefix('='))
}

/// `sets same FOLDER [player=PROGRAM] [seed=1] [lives=10] [seconds=60]`: plays lives with the real player and compares.
fn same(args: &[String]) -> Result<bool, String> {
    let folder = PathBuf::from(args.first().filter(|arg| !arg.contains('=')).ok_or("it needs a folder")?);
    let number = |name: &str, usual: f64| {
        value(args, name).map_or(Ok(usual), |text| text.parse().map_err(|_| format!("'{name}' needs a number")))
    };
    let player = Player { program: value(args, "player").unwrap_or("deck-play").into(), folder };
    let first = number("seed", 1.0)? as u64;
    let (mut right, mut frames) = (true, 0);
    for seed in first..first + number("lives", 10.0)? as u64 {
        let (songs, life) = wild(seed, 4, number("seconds", 60.0)?);
        match player.same(&songs, &life) {
            Ok(count) => {
                frames += count;
                println!("yes seed {seed}: {count} frames and {} steps, every bit is the same", life.steps.len());
            }
            Err(why) => {
                right = false;
                println!("NO  seed {seed}: {why}");
            }
        }
    }
    println!("{frames} frames were the same");
    Ok(right)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (word, rest) = args.split_first().map_or(("", &[][..]), |(word, rest)| (word.as_str(), rest));
    let done = match word {
        "same" => same(rest),
        _ => Err(format!("there is no word '{word}'. It can be: same")),
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(why) => {
            eprintln!("sets {word}: {why}");
            ExitCode::from(2)
        }
    }
}
