//! Makes up whole tracks, finds their beats, and prints how far off the answers are:
//!   cargo run --release -p beat-finder --example exam -- random 0 100
//! `random` is dance music at a steady tempo. `live` is people who play without a click, where the right answer is that
//! there is no steady tempo. The two numbers are the first seed and the one after the last. Each seed is another track.

#[path = "../tests/made_up/mod.rs"]
mod made_up;

use beat_finder::{Found, find};
use made_up::{Recipe, make};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

struct Answer {
    seed: u64,
    found: Option<Found>,
    /// How far the grid is from the kick or snare where it is furthest off, and from the last beat. In ms.
    worst: f64,
    last: f64,
    seconds: f64,
    text: String,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let numbers: Vec<u64> = args.iter().skip(1).filter_map(|a| a.parse().ok()).collect();
    let (Some(kind @ ("random" | "live")), [from, to]) = (args.first().map(String::as_str), &numbers[..]) else {
        eprintln!("Say random or live, and two numbers.");
        std::process::exit(1);
    };
    let next = AtomicU64::new(*from);
    let answers = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= *to {
                        break;
                    }
                    let answer = one(kind, seed);
                    answers.lock().unwrap().push(answer);
                }
            });
        }
    });
    let mut answers = answers.into_inner().unwrap();
    answers.sort_by_key(|a| a.seed);
    for a in &answers {
        let found = a.found.map_or("no steady tempo".into(), |f| {
            format!("{:.4} BPM, sure {:.2}, worst {:.1} ms, last {:.1} ms", f.bpm, f.sure, a.worst, a.last)
        });
        println!("{}: {} -> {found}, in {:.2} s", a.seed, a.text, a.seconds);
    }
    let count = |test: &dyn Fn(&Answer) -> bool| answers.iter().filter(|a| test(a)).count();
    let right = |a: &Answer| a.worst.abs() < 5.0 && a.last.abs() < 5.0;
    println!(
        "{} tracks: {} without a steady tempo, {} on each kick within 5 ms, {} within 10 ms, {} wrong and sure of it. \
         The slowest took {:.2} s.",
        answers.len(),
        count(&|a| a.found.is_none()),
        count(&|a| a.found.is_some() && right(a)),
        count(&|a| a.found.is_some() && a.worst.abs() < 10.0 && a.last.abs() < 10.0),
        count(&|a| a.found.is_some_and(|f| f.sure >= 0.8) && a.worst.abs() >= 10.0),
        answers.iter().map(|a| a.seconds).fold(0.0, f64::max),
    );
}

fn one(kind: &str, seed: u64) -> Answer {
    let recipe = if kind == "live" { Recipe::live(seed) } else { Recipe::random(seed) };
    let made = make(&recipe);
    let start = Instant::now();
    let found = find(&made.track);
    let seconds = start.elapsed().as_secs_f64();
    let off = |time: f64| {
        let Some(f) = found else { return 0.0 };
        let gap = 60.0 / f.bpm;
        let beat = ((time - f.first) / gap).round();
        (f.first + beat * gap - time) * 1000.0
    };
    let worst = made.hit.iter().map(|t| off(*t)).fold(0.0_f64, |a, b| if b.abs() > a.abs() { b } else { a });
    let text = format!(
        "{:?} at {:.3}, {:.0} s, {} kHz, attack {} ms",
        recipe.style,
        recipe.bpm,
        recipe.seconds,
        recipe.rate / 1000,
        recipe.attack_ms
    );
    Answer { seed, found, worst, last: off(*made.beats.last().unwrap()), seconds, text }
}
