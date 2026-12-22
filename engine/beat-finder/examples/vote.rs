#[path = "../tests/made_up/mod.rs"]
mod made_up;
fn main() {
    let v = 8;
    for seed in std::env::args().skip(1).map(|a| a.parse::<u64>().unwrap()) {
        let mut recipe = made_up::Recipe::random(seed);
        recipe.seconds = 90.0;
        recipe.intro = recipe.intro.min(32);
        recipe.pause = (0, 0);
        let made = made_up::make(&recipe);
        let mut all = beat_finder::variants(&made.track);
        all.sort_by(|a, b| b.1[v].total_cmp(&a.1[v]));
        println!(
            " -> {seed} {:?} {:.3} gap {:.0} a{} c{} sq{} sw{} ob{:.2} rb{:.2} pads{:.2} tune{:.2} hats{:.2}",
            recipe.style, recipe.bpm, 60000.0 / recipe.bpm, recipe.attack_ms, recipe.click, recipe.squeeze, recipe.swing, recipe.offbeat_bass,
            recipe.rolling_bass, recipe.pads, recipe.tune, recipe.hats
        );
        for (f, s) in all.iter().take(4) {
            let gap = 60.0 / f.bpm;
            let off = |t: f64| {
                let n = ((t - f.first) / gap).round();
                (f.first + n * gap - t) * 1000.0
            };
            let s: Vec<String> = s.iter().map(|x| format!("{x:.1}")).collect();
            println!(" ->     {:.3} {:.1} {:.1} full {:.2} {}", f.bpm, off(made.hit[0]), off(*made.hit.last().unwrap()), f.sure, s.join(" "));
        }
    }
}
