//! The second exam for key lock. Our machine and "no key lock" play the same songs, which a seed chooses, and one table
//! says what a DJ would hear. To add a machine, see [`PLAYERS`].
//!
//! `cargo run --release -p deck-bench --example key_lock_exam -- [options]`
//!
//! - `--seed N`: another whole number gives other songs and tempos (1 if it is left out);
//! - `--only NAME`: one player (`own` or `"no key lock"`), next to `perfect`;
//! - `--small`: a few of the songs, for a pull request;
//! - `--skip-time`: no times, because they mean nothing on a shared machine;
//! - `--at-most N`: fails when the score of a machine is above this number;
//! - `--cases NAME`: also lists where this machine fails, so that it can be heard again;
//! - `--check`: plants a fault in the perfect sound for each line, and says whether the exam finds it. Changes that nobody
//!   hears must pass.
//!
//! What each line means: `engine/notes/03-key-lock-measures.md`.

#[path = "stretch_lab/memory.rs"]
mod memory;
#[path = "key_lock_exam/print.rs"]
mod print;
#[path = "key_lock_exam/time.rs"]
mod time;

use deck_bench::measure::stretch::second::faults::{FAULTS, HARMLESS};
use deck_bench::measure::stretch::second::{Case, LINES, Observation, Prepared, Seen, Zone, cases, line, score};
use deck_bench::measure::stretch::{play, without_key_lock};
use deck_core::{Frame, MakeStretch};
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// Something that takes the exam.
pub trait Player: Sync {
    fn name(&self) -> &'static str;
    /// The whole song on its ride, from the first frame.
    fn play(&self, prepared: &Prepared) -> Vec<Frame>;
    /// What a deck needs to play with it, for the time and the memory.
    fn machine(&self) -> Option<MakeStretch> {
        None
    }
    /// Whether the notes keep their pitch. If not, they are expected where the tempo puts them.
    fn keeps_pitch(&self) -> bool {
        true
    }
}

/// Everything that takes the exam. Another machine needs one line here, and its crate in `bench/Cargo.toml`.
const PLAYERS: [&dyn Player; 3] = [&Machine("own", stretch_own::make), &Record, &Perfect];

/// A grain machine: its name, and what makes it.
struct Machine(&'static str, MakeStretch);

impl Player for Machine {
    fn name(&self) -> &'static str {
        self.0
    }
    fn play(&self, prepared: &Prepared) -> Vec<Frame> {
        play(self.1(prepared.case.rate).as_mut(), &prepared.track, &prepared.ride, prepared.frames)
    }
    fn machine(&self) -> Option<MakeStretch> {
        Some(self.1)
    }
}

/// No key lock, like a record: the pitch follows the tempo.
struct Record;

impl Player for Record {
    fn name(&self) -> &'static str {
        "no key lock"
    }
    fn play(&self, prepared: &Prepared) -> Vec<Frame> {
        without_key_lock(&prepared.track, &prepared.ride, prepared.frames)
    }
    fn keeps_pitch(&self) -> bool {
        false
    }
}

/// Drawn directly on the ride, with other turns and another noise. Nobody hears that, so it shows that the exam is fair.
struct Perfect;

impl Player for Perfect {
    fn name(&self) -> &'static str {
        PERFECT
    }
    fn play(&self, prepared: &Prepared) -> Vec<Frame> {
        prepared.perfect(&prepared.song, prepared.case.which % 2 == 1)
    }
}

const PERFECT: &str = "perfect";

/// Does `work` for each case, a few at a time, and keeps their order.
fn each<T: Send>(cases: &[Case], work: impl Fn(&Prepared) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(6);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(case) = cases.get(i) else { break };
                    let result = work(&case.prepare());
                    done.lock().expect("no thread stops while it holds this").push((i, result));
                }
            });
        }
    });
    let mut done = done.into_inner().expect("no thread stops while it holds this");
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, result)| result).collect()
}

/// One number for each line and zone.
fn seen(all: &[Observation]) -> Vec<Seen> {
    let mut found = Vec::new();
    for line in 0..LINES.len() {
        for zone in Zone::ALL {
            let values: Vec<f64> = all.iter().filter(|o| o.line == line && o.zone == zone).map(|o| o.value).collect();
            found.extend(Seen::new(line, zone, &values));
        }
    }
    found
}

fn check(seed: u64, small: bool) -> bool {
    let cases = cases(seed, small);
    println!("Perfect sounds with one fault each. The numbers are for tempos up to 8%, then for the others.\n");
    let parts = each(&cases, |prepared| {
        let part = FAULTS.iter().enumerate().filter(|(_, fault)| fault.part == prepared.case.part);
        part.map(|(i, fault)| (i, prepared.listen(&fault.how.plant(prepared), false))).collect::<Vec<_>>()
    });
    let mut right = true;
    let harmless = each(&cases, |prepared| {
        HARMLESS.iter().map(|(_, how)| prepared.listen(&how.plant(prepared), false)).collect::<Vec<_>>()
    });
    for (i, (what, _)) in HARMLESS.iter().enumerate() {
        let all: Vec<Observation> = harmless.iter().flat_map(|case| case[i].clone()).collect();
        let fails: Vec<String> = seen(&all)
            .iter()
            .filter(|seen| !seen.passes())
            .map(|seen| format!("{} ({})", LINES[seen.line].name, print::number(seen.value)))
            .collect();
        println!("{:14} {what} {}", if fails.is_empty() { "passes" } else { "NOT FAIR" }, fails.join("; "));
        right &= fails.is_empty();
    }
    for (i, fault) in FAULTS.iter().enumerate() {
        let all: Vec<Observation> =
            parts.iter().flatten().filter(|(n, _)| *n == i).flat_map(|(_, found)| found.clone()).collect();
        let seen = seen(&all);
        let wanted: Vec<&Seen> = seen.iter().filter(|s| s.line == line(fault.line)).collect();
        let found = !wanted.is_empty() && wanted.iter().all(|s| !s.passes());
        let elsewhere: Vec<&str> = seen
            .iter()
            .filter(|s| !s.passes())
            .map(|s| LINES[s.line].name)
            .filter(|name| *name != fault.line && !fault.also.contains(name))
            .collect();
        let numbers: Vec<String> = wanted.iter().map(|s| print::number(s.value)).collect();
        let verdict = if !found {
            "NOT FOUND"
        } else if elsewhere.is_empty() {
            "found"
        } else {
            "ALSO ELSEWHERE"
        };
        println!(
            "{verdict:14} {:40} {:40} {} (limit {}) {}",
            fault.what,
            fault.line,
            numbers.join(", "),
            LINES[line(fault.line)].limit,
            elsewhere.join("; ")
        );
        right &= found && elsewhere.is_empty();
    }
    right
}

fn main() -> ExitCode {
    let (mut seed, mut small, mut skip_time, mut checks) = (1, false, false, false);
    let (mut only, mut listed, mut at_most) = (None, None, None);
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        let mut number = |name: &str| {
            let number: Option<f64> = arguments.next().and_then(|n| n.parse().ok());
            number.ok_or_else(|| eprintln!("{name} needs a number after it"))
        };
        match argument.as_str() {
            "--seed" => match number("--seed") {
                Ok(n) => seed = n as u64,
                Err(()) => return ExitCode::FAILURE,
            },
            "--at-most" => match number("--at-most") {
                Ok(n) => at_most = Some(n),
                Err(()) => return ExitCode::FAILURE,
            },
            "--small" => small = true,
            "--skip-time" => skip_time = true,
            "--check" => checks = true,
            "--only" => only = arguments.next(),
            "--cases" => listed = arguments.next(),
            other => {
                eprintln!("unknown option {other}. The options are at the top of key_lock_exam.rs");
                return ExitCode::FAILURE;
            }
        }
    }
    let begun = Instant::now();
    if checks {
        let right = check(seed, small) & time::check();
        println!("\n{:.0} s.", begun.elapsed().as_secs_f64());
        return if right { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    let players: Vec<&dyn Player> = PLAYERS
        .into_iter()
        .filter(|p| only.as_deref().is_none_or(|only| only == p.name() || p.name() == PERFECT))
        .collect();
    // Otherwise a wrong name would pass every limit.
    if let Some(name) = only.filter(|only| players.iter().all(|p| p.name() != only)) {
        eprintln!("no player is called {name}. They are in PLAYERS, in key_lock_exam.rs");
        return ExitCode::FAILURE;
    }
    let cases = cases(seed, small);
    let heard = each(&cases, |prepared| {
        let listen = |player: &&dyn Player| {
            let found = prepared.listen(&player.play(prepared), !player.keeps_pitch());
            found.into_iter().map(|observation| (prepared.case, observation)).collect::<Vec<_>>()
        };
        players.iter().map(listen).collect::<Vec<_>>()
    });
    let mut results = Vec::new();
    for (i, player) in players.iter().enumerate() {
        let found: Vec<(Case, Observation)> = heard.iter().flat_map(|case| case[i].clone()).collect();
        let mut all: Vec<Observation> = found.iter().map(|(_, observation)| observation.clone()).collect();
        if !skip_time {
            all.extend(time::measure(*player));
        }
        if listed.as_deref() == Some(player.name()) {
            print::cases(player.name(), &found, &seen(&all));
        }
        results.push(seen(&all));
    }
    print::table(&players, &results);
    let count: usize = results.iter().flatten().map(|seen| seen.count).sum();
    println!("\nSeed {seed}: {count} numbers in {:.0} s.", begun.elapsed().as_secs_f64());
    let perfect = players.iter().zip(&results).filter(|(p, _)| p.name() == PERFECT);
    let mut fair = true;
    for wrong in perfect.flat_map(|(_, seen)| seen).filter(|seen| !seen.passes()) {
        println!("NOT FAIR: a perfect sound fails at \"{}\"", LINES[wrong.line].name);
        fair = false;
    }
    let machines = players.iter().zip(&results).filter(|(p, _)| p.machine().is_some());
    let too_high = machines.filter(|(_, seen)| at_most.is_some_and(|most| score(seen).1 > most)).count();
    if fair && too_high == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
