//! The robot: the same orders give the same answers, nothing breaks it, and a drawing that stands still holds nothing up.
use deck_screen::{options::Options, robot::Robot};
use serde_json::Value;
use std::ffi::OsString;

fn robot(args: &str) -> Robot {
    let args = format!("--robot --today 20000 --scale 0.5 --songs 500 {args}");
    Robot::new(&Options::read(args.split_whitespace().map(OsString::from)).unwrap()).unwrap()
}

fn say(robot: &mut Robot, orders: &str) -> Value {
    let mut last = Value::Null;
    for order in orders.split(',').map(str::trim) {
        last = robot.answer(order);
        assert_eq!(last["ok"], true, "{order}: {last}");
    }
    last
}

const LOAD: &str = "wait 100, tap browse, wait 400, tap knob, wait 200";

#[test]
fn it_loads_plays_and_comes_back_to_the_waveform() {
    let mut robot = robot("");
    let state = say(&mut robot, &format!("{LOAD}, state"));
    assert_eq!((&state["screen"], &state["deck"]["state"]), (&"wave".into(), &"paused".into()), "{state}");
    let state = say(&mut robot, "tap play, wait 1940, state");
    assert_eq!(state["deck"]["state"], "playing");
    let place = state["deck"]["place"].as_f64().unwrap();
    assert!((place - 2.0).abs() < 0.03, "after 2 seconds it is at {place}");
    let state = say(&mut robot, "tap four, wait 100, state");
    assert_eq!(state["deck"]["loop"]["beats"], 4.0);
    // Chapter 4: one press goes back, from a list and from the search, and the music plays on.
    for screen in ["browse", "search"] {
        assert_eq!(say(&mut robot, &format!("tap {screen}, wait 100, state"))["screen"], screen);
        let state = say(&mut robot, "tap waveform, state");
        assert_eq!((&state["screen"], &state["deck"]["state"]), (&"wave".into(), &"playing".into()));
    }
    assert_eq!(state["panics"], 0);
}

#[test]
fn the_same_orders_give_the_same_answers() {
    let orders = format!(
        "{LOAD}, tap play, wait 777, turn 2, tap eight, wait 1234, freeze 300, tap slip, wait 500, tap browse, turn 40 30, \
         state, tap search, finger 400 500, wait 33, state, down push-on, wait 500, up push-on, tempo 3.3, state"
    );
    let run = || {
        let mut robot = robot("--body");
        orders.split(',').map(|order| robot.answer(order.trim()).to_string()).collect::<Vec<_>>()
    };
    let (one, two) = (run(), run());
    assert!(one.iter().zip(&two).all(|(a, b)| a == b));
}

#[test]
fn a_mistake_gets_an_answer_and_changes_nothing() {
    let mut robot = robot("");
    for order in
        ["", "jump", "tap nothing", "tap play play", "touch down 1", "turn x", "wait -5", "turn 999999999", "stick"]
    {
        let answer = robot.answer(order);
        assert!(answer["ok"] == false && answer["why"].is_string(), "{order}: {answer}");
    }
    assert_eq!(robot.answer("state")["deck"]["state"], "empty");
}

#[test]
fn random_hands_break_nothing() {
    let buttons: Vec<&str> = deck_controls::Button::ALL.iter().map(|button| button.name()).collect();
    for body in ["", "--body"] {
        let mut robot = robot(body);
        say(&mut robot, &format!("{LOAD}, tap play"));
        let mut dice = 12_345_u64;
        let mut roll = |sides: u64| {
            dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (dice >> 33) % sides
        };
        for n in 0..1500 {
            let button = buttons[roll(18) as usize];
            let (x, y) = (roll(1400) as i64 - 60, roll(1100) as i64 - 60);
            let order = match roll(9) {
                0 => format!("down {button}"),
                1 => format!("up {button}"),
                2 => format!("tap {button}"),
                3 => format!("turn {} {}", roll(9) as i64 - 4, roll(60) + 1),
                4 => format!("touch down {x} {y}"),
                5 => format!("touch move {x} {y}"),
                6 => format!("touch up {x} {y}"),
                7 => format!("scroll {x} {y} {}", roll(200) as i64 - 100),
                _ => format!("wait {}", roll(500)),
            };
            assert_eq!(robot.answer(&order)["ok"], true, "{order}");
            if n % 100 == 0 {
                assert_eq!(robot.answer("state")["panics"], 0, "after {order}");
            }
        }
        assert_eq!(robot.answer("state")["panics"], 0);
    }
}

#[test]
fn a_drawing_that_stands_still_holds_nothing_up() {
    let mut robot = robot("--clock real");
    say(&mut robot, &format!("wait 500, {LOAD}, wait 300"));
    let state = say(&mut robot, "freeze 1000, wait 100, tap play, wait 300, state");
    assert_eq!((&state["frozen"], &state["deck"]["state"]), (&true.into(), &"playing".into()), "{state}");
    let state = say(&mut robot, "wait 1000, state");
    assert_eq!((&state["frozen"], &state["deck"]["state"]), (&false.into(), &"playing".into()), "{state}");
}

/// Whether the machine itself stood still. On a shared one, a processor is away now and then for longer than a block of
/// sound lasts, and no program can do anything about that. One thread on each processor does nothing but wake up on time,
/// like the thread of the sound. A processor that was away is late for both.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
mod machine {
    use deck_screen::clock::{self, MS, Nanos};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use std::thread::{self, JoinHandle};

    /// How long a block of the pretended card lasts: 256 frames.
    const BLOCK: Nanos = 256 * clock::SECOND / 48_000;
    /// Each thread wakes so often. A processor that is away for a whole block makes it late by what is left of that.
    const EACH: Nanos = 2 * MS;

    /// A moment at which a processor came back, and how long it was away.
    type Away = (Nanos, Nanos);

    pub struct Watch(Arc<AtomicBool>, Vec<JoinHandle<Vec<Away>>>);

    pub fn watch() -> Watch {
        let stop = Arc::new(AtomicBool::new(false));
        let many = thread::available_parallelism().map_or(1, usize::from);
        let one = |cpu: usize| {
            let stop = stop.clone();
            thread::spawn(move || {
                // SAFETY: zeros are an empty set, and the calls only read it. They change this thread and no other.
                unsafe {
                    let mut set: libc::cpu_set_t = std::mem::zeroed();
                    libc::CPU_SET(cpu, &mut set);
                    libc::sched_setaffinity(0, size_of_val(&set), &set);
                }
                clock::be_exact();
                let mut late = Vec::new();
                while !stop.load(Ordering::Relaxed) {
                    let next = clock::now() + EACH;
                    clock::sleep_until(next);
                    let now = clock::now();
                    late.extend(Some((now, now - next)).filter(|(_, late)| *late > BLOCK - EACH - MS / 3));
                }
                late
            })
        };
        Watch(stop.clone(), (0..many).map(one).collect())
    }

    impl Watch {
        /// `late` says when the count of late blocks was seen to rise, and by how many. Gives back those that no processor
        /// can have made late in the moment before: the engine counts a block that was left out a few blocks later.
        pub fn own(self, late: &[(Nanos, u64)]) -> Vec<(Nanos, u64)> {
            self.0.store(true, Ordering::Relaxed);
            let away: Vec<_> = self.1.into_iter().flat_map(|one| one.join().expect("it only sleeps")).collect();
            println!(
                "a processor was away {} times, for up to {:?} ns",
                away.len(),
                away.iter().map(|one| one.1).max()
            );
            let near =
                |seen: Nanos| away.iter().filter(move |(back, _)| (back - 5 * MS..back + 100 * MS).contains(&seen));
            let blocks = |seen| near(seen).map(|(_, long)| long / BLOCK + 1).sum::<u64>();
            late.iter().filter(|(seen, many)| *many > blocks(*seen)).copied().collect()
        }
    }
}

/// The sound never waits (`../SPEC.md`). It takes a minute, and it needs a machine that isn't busy:
/// `cargo test --release -p deck-screen --test robot -- --ignored --nocapture`
#[test]
#[ignore]
fn a_minute_of_music_while_the_drawing_stands_still_again_and_again() {
    let mut robot = robot("--clock real --scale 1");
    say(&mut robot, &format!("wait 500, {LOAD}, wait 500, tap play, wait 500"));
    #[cfg(target_os = "linux")]
    let machine = machine::watch();
    let before = say(&mut robot, "state");
    let late = |state: &Value| state["sound"]["late_blocks"].as_u64().unwrap();
    // Looks each 20 ms whether a block was late.
    let (mut count, mut rises, mut waits) = (late(&before), Vec::new(), Vec::new());
    let mut pass = |robot: &mut Robot, ms: u64| {
        for _ in 0..ms / 20 {
            let now = late(&say(robot, "wait 20, deck"));
            if now > count {
                rises.push((deck_screen::clock::now(), now - count));
                count = now;
            }
        }
    };
    for _ in 0..24 {
        // Play is pressed twice while nothing is drawn: it stops, and it goes on.
        for expected in ["paused", "playing"] {
            if expected == "paused" {
                say(&mut robot, "freeze 2000");
            }
            pass(&mut robot, if expected == "paused" { 500 } else { 400 });
            let since = std::time::Instant::now();
            say(&mut robot, "down play");
            while robot.answer("deck")["deck"]["state"] != expected {
                assert!(since.elapsed().as_secs() < 2, "Play did nothing");
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
            waits.push(since.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(robot.answer("state")["frozen"], true);
            say(&mut robot, "up play");
        }
        pass(&mut robot, 1100);
    }
    pass(&mut robot, 100);
    let after = say(&mut robot, "state");
    waits.sort_by(f64::total_cmp);
    println!("before: {}\nafter:  {}", before["sound"], after["sound"]);
    println!(
        "from the press until it is heard, {} times: {:.1} to {:.1} ms",
        waits.len(),
        waits[0],
        waits[waits.len() - 1]
    );
    println!("late blocks, when and how many: {rises:?}");
    #[cfg(target_os = "linux")]
    let rises = machine.own(&rises);
    assert!(rises.is_empty(), "late blocks that the machine didn't make: {rises:?}");
    assert_eq!(after["sound"]["late_presses"], before["sound"]["late_presses"]);
    // 11.7 ms is the usual delay with this card.
    assert!(waits[waits.len() - 1] < 40.0, "{waits:?}");
}
