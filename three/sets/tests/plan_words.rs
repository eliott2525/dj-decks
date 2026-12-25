//! What a plan says about itself must be true: its diary, the moment of each failure, and how often something fails.

use deck_sets::plan::{Do, Plan, Trouble};

/// Which seeds. `PLAN_SEEDS=1000` takes others than usual.
fn seeds(many: u64) -> std::ops::Range<u64> {
    let first = std::env::var("PLAN_SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    first..first + many
}

/// A player that fails during a scratch must have got that scratch.
#[test]
fn a_scratch_of_the_diary_is_in_the_script() {
    let (mut all, mut gone) = (0, Vec::new());
    for seed in seeds(100) {
        let plan = Plan::make(seed, 120.0, Trouble::Worst);
        for (at, _) in plan.diary.iter().filter(|(_, words)| words.starts_with("Scratches")) {
            all += 1;
            let mut steps = plan.lives.iter().flatten().flat_map(|life| &life.steps);
            if !steps.any(|step| matches!(step.what, Do::Scratch(..)) && (step.at - at).abs() < 1e-3) {
                gone.push(format!("seed {seed} at {at:.3}"));
            }
        }
    }
    println!("{} of {all} scratches are missing", gone.len());
    assert!(all > 200 && gone.is_empty(), "{} of {all} scratches are in no script: {gone:?}", gone.len());
}
