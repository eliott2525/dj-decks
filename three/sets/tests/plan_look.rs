//! No test, but a look at both decks of a plan and at each press, for whoever finds a mistake in one:
//! LOOK="325 none 120 6950 6990" cargo test --test plan_look -- --ignored --nocapture
use deck_sets::plan::Plan;
use deck_sets::plan::follow::Event;

#[test]
#[ignore = "only prints"]
fn look() {
    let words = std::env::var("LOOK").unwrap();
    let words: Vec<&str> = words.split(' ').collect();
    let number = |n: usize| words[n].parse::<f64>().unwrap();
    let plan = Plan::make(number(0) as u64, number(2), words[1].parse().unwrap());
    let mut next = 0.0;
    plan.follow(|world, event| {
        if !(number(3)..number(4)).contains(&world.now) || matches!(event, Event::Look) && world.now < next {
            return;
        }
        if let Event::Turn(_) = event {
            return;
        }
        next = world.now + 1.0;
        let deck = |n: usize| {
            world.decks[n].as_ref().map_or("gone".into(), |d| {
                format!(
                    "{} beat {:.4} at {:.4} {}",
                    if d.sounds() { "plays" } else { "still" },
                    d.beat(),
                    d.place,
                    d.heard_bpm()
                )
            })
        };
        println!("{:.4}  {:<60} {:<60} {event:?}", world.now, deck(0), deck(1));
    });
}
