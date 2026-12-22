//! Which grain machine becomes our key lock? This program plays the same sounds through every candidate, measures what
//! comes out, and prints one table with the winner of each line and an overall view.
//!
//! `cargo run --release -p deck-bench --example stretch_lab -- [options]`
//!
//! - `--fast`: 48 kHz and five tempos only, for a first look;
//! - `--only NAME`: one candidate (`own`, `bungee`, `signalsmith`), next to the reference sounds;
//! - `--all`: every single number too, with its tempo and rate;
//! - `--hour`: also plays an hour, to see whether the kicks are still in place at its end;
//! - `--exam SEED`: the same measures and the same score, on other sounds and tempos that this whole number chooses;
//! - `--clips FOLDER`: writes sounds for a blind test instead of measuring.
//!
//! What each line means for the ear: `engine/notes/03-key-lock-measures.md`.

#[path = "stretch_lab/clips.rs"]
mod clips;
#[path = "stretch_lab/lines.rs"]
mod lines;
#[path = "stretch_lab/memory.rs"]
mod memory;
#[path = "stretch_lab/table.rs"]
mod table;
#[path = "stretch_lab/tasks.rs"]
mod tasks;

use deck_bench::measure::stretch::Windows;
use deck_core::Stretch;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::process::ExitCode;

/// Something that plays the test sounds.
#[derive(Clone, Copy)]
pub struct Player {
    pub name: &'static str,
    pub way: Way,
    /// Whether it can win. The others only show what the numbers mean.
    pub candidate: bool,
}

#[derive(Clone, Copy)]
pub enum Way {
    Machine(fn(u32) -> Box<dyn Stretch>),
    /// Calculated directly at the new tempo, with notes turned and drums that keep their length. Nobody hears that.
    Perfect,
    /// Without key lock, like a record: kicks stay sharp and notes are out of tune.
    Record,
}

const PLAYERS: [Player; 6] = [
    Player { name: "own", way: Way::Machine(stretch_own::make), candidate: true },
    Player { name: "bungee", way: Way::Machine(stretch_bungee::make), candidate: true },
    Player { name: "signalsmith", way: Way::Machine(stretch_signalsmith::make), candidate: true },
    Player { name: "simple", way: Way::Machine(|rate| Box::new(Windows::new(rate))), candidate: false },
    Player { name: "no key lock", way: Way::Record, candidate: false },
    Player { name: "perfect", way: Way::Perfect, candidate: false },
];

/// Whether its code is there. A candidate that nobody has written yet stops with `todo!`, and is left out.
fn written(player: &Player) -> bool {
    let Way::Machine(make) = player.way else { return true };
    let Err(problem) = catch_unwind(AssertUnwindSafe(|| drop(make(48_000)))) else { return true };
    let text = problem.downcast_ref::<String>().cloned().unwrap_or_default();
    println!("{} is left out: {}", player.name, if text.is_empty() { "it stopped" } else { &text });
    false
}

fn main() -> ExitCode {
    let mut options = tasks::Options::default();
    let mut only = None;
    let mut all = false;
    let mut folder: Option<PathBuf> = None;
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--fast" => options.fast = true,
            "--hour" => options.hour = true,
            "--exam" => {
                let Some(seed) = arguments.next().and_then(|seed| seed.parse().ok()) else {
                    eprintln!("--exam needs a whole number after it");
                    return ExitCode::FAILURE;
                };
                options.exam = Some(seed);
            }
            "--all" => all = true,
            "--only" => only = arguments.next(),
            "--clips" => folder = arguments.next().map(PathBuf::from),
            other => {
                eprintln!(
                    "unknown option {other}. Try --fast, --exam SEED, --hour, --all, --only NAME or --clips FOLDER"
                );
                return ExitCode::FAILURE;
            }
        }
    }
    // A panic is reported in the table, so its own message would only be in the way.
    std::panic::set_hook(Box::new(|_| {}));
    let short = options.exam.is_some() && PLAYERS.iter().any(|p| p.candidate && only.as_deref() == Some(p.name));
    let players: Vec<Player> = PLAYERS
        .into_iter()
        .filter(|p| !p.candidate || only.as_deref().is_none_or(|only| only == p.name))
        // An exam of one candidate must be short, and `perfect` is enough to see that it is fair.
        .filter(|p| !short || p.candidate || matches!(p.way, Way::Perfect))
        .filter(written)
        .collect();

    if let Some(folder) = folder {
        return match clips::write(&players, &folder) {
            Ok(count) => {
                println!("{count} files in {}. Listen first, then open answers.txt.", folder.display());
                ExitCode::SUCCESS
            }
            Err(problem) => {
                eprintln!("could not write the clips: {problem}");
                ExitCode::FAILURE
            }
        };
    }
    let (found, problems) = tasks::run(&players, options);
    if all {
        table::everything(&players, &found);
    }
    table::closer(&players, &found);
    table::print(&players, &found);
    for problem in &problems {
        println!("PROBLEM: {problem}");
    }
    if problems.is_empty() {
        return ExitCode::SUCCESS;
    }
    println!("A player with a problem has no numbers for what went wrong, so don't compare its total.");
    ExitCode::FAILURE
}
