#[path = "../tests/made_up/mod.rs"]
mod made_up;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (from, to): (u64, u64) = (args[1].parse().unwrap(), args[2].parse().unwrap());
    let next = AtomicU64::new(from);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= to {
                        break;
                    }
                    one(&args[0], seed);
                }
            });
        }
    });
}
fn one(kind: &str, seed: u64) {
    let recipe = if kind == "live" { made_up::Recipe::live(seed) } else { made_up::Recipe::random(seed) };
    let made = made_up::make(&recipe);
    let start = Instant::now();
    let (found, text) = beat_finder::look(&made.track);
    let took = start.elapsed().as_secs_f64();
    let f = found.unwrap_or(beat_finder::Found { bpm: 1.0, first: 0.0, sure: 0.0 });
    let gap = 60.0 / f.bpm;
    let off = |t: f64| {
        let n = ((t - f.first) / gap).round();
        (f.first + n * gap - t) * 1000.0
    };
    let worst = made.hit.iter().map(|t| off(*t)).fold(0.0_f64, |a, b| if b.abs() > a.abs() { b } else { a });
    println!(
        "{seed} {:?} {:.3} a{} c{} sq{} v{} sw{} ob{:.2} rb{:.2} d{} {}k -> {} {:.4} worst {worst:.1} end {:.1} {took:.2}s{text}",
        recipe.style,
        recipe.bpm,
        recipe.attack_ms,
        recipe.click,
        recipe.squeeze,
        recipe.volume,
        recipe.swing,
        recipe.offbeat_bass,
        recipe.rolling_bass,
        recipe.duck as u8,
        recipe.rate / 1000,
        if found.is_some() { "found" } else { "NONE" },
        f.bpm,
        off(*made.beats.last().unwrap())
    );
}
