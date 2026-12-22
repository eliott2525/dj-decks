#[path = "../tests/made_up/mod.rs"]
mod made_up;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
fn main() {
    let args: Vec<u64> = std::env::args().skip(1).map(|a| a.parse().unwrap()).collect();
    let next = AtomicU64::new(args[0]);
    let bad: Mutex<Vec<Vec<String>>> = Mutex::new(vec![Vec::new(); 13]);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= args[1] {
                        break;
                    }
                    let mut recipe = made_up::Recipe::random(seed);
                    recipe.seconds = 90.0;
                    recipe.intro = recipe.intro.min(32);
                    recipe.pause = (0, 0);
                    let made = made_up::make(&recipe);
                    let all = beat_finder::variants(&made.track);
                    for v in 0..13 {
                        let best = all.iter().max_by(|a, b| a.1[v].total_cmp(&b.1[v]));
                        let Some((f, _)) = best else {
                            println!("{seed} nothing");
                            break;
                        };
                        let gap = 60.0 / f.bpm;
                        let worst = made
                            .hit
                            .iter()
                            .map(|t| ((t - f.first) / gap - ((t - f.first) / gap).round()).abs() * gap * 1000.0)
                            .fold(0.0, f64::max);
                        if worst > 12.0 {
                            let what = if (f.bpm / recipe.bpm - 1.0).abs() > 0.002 { "tempo" } else { "place" };
                            bad.lock().unwrap()[v].push(format!("{seed}{:?}{what}", recipe.style));
                        }
                    }
                }
            });
        }
    });
    for (v, list) in bad.lock().unwrap().iter().enumerate() {
        println!(" -> {v}: {} {}", list.len(), list.join(" "));
    }
}
