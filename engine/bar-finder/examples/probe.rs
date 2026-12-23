use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
#[path = "../../beat-finder/tests/made_up/mod.rs"]
mod made_up;
fn main() {
    for file in std::env::args().skip(1) {
        let start = Instant::now();
        let model = bar_finder::Model::open(Path::new(&file)).unwrap();
        println!("{file}: opened in {:.2} s", start.elapsed().as_secs_f64());
        let made = made_up::make(&made_up::Recipe::plain(1, 124.0, 120.0));
        let start = Instant::now();
        let heard = model.listen(&made.track, &AtomicBool::new(false)).unwrap().unwrap();
        println!("listened to 2 minutes in {:.2} s", start.elapsed().as_secs_f64());
        let peaks = |l: &[f32]| {
            (1..l.len() - 1)
                .filter(|&i| l[i] > 0.0 && l[i] >= l[i - 1] && l[i] > l[i + 1])
                .take(12)
                .map(|i| format!("{:.2}:{:.1}", i as f64 / 50.0, l[i]))
                .collect::<Vec<_>>()
                .join(" ")
        };
        println!("beats {}\nfirst {}", peaks(&heard.beat), peaks(&heard.first));
    }
}
