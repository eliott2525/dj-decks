//! What each press does to the deck: C1 to C10.

use crate::files::{KICKS, STEADY, folder_with};
use crate::robot::{Music, Robot, Seen};

const SIZES: [(&str, f64); 8] =
    [("1/4", 0.25), ("1/2", 0.5), ("1", 1.0), ("2", 2.0), ("4", 4.0), ("8", 8.0), ("16", 16.0), ("32", 32.0)];

fn near(a: f64, b: f64, far: f64) -> bool {
    (a - b).abs() <= far
}

/// How fast the track moves: 1 is as it was recorded.
fn speed(robot: &mut Robot) -> f64 {
    robot.wait(100);
    let old = robot.deck();
    robot.wait(1000);
    let new = robot.deck();
    (new.place() - old.place()) / (new.time() - old.time())
}

/// Presses and lets go without any time in between.
fn press(robot: &mut Robot, button: &str) {
    robot.say(&format!("down {button}"));
    robot.say(&format!("up {button}"));
}

/// Loop in and Loop out this much later, without quantize: a loop without a number of beats.
fn loop_of_seconds(robot: &mut Robot, ms: u32) -> Seen {
    if robot.deck().yes("/deck/quantize") {
        robot.all(&["tap quantize", "wait 500"]);
    }
    robot.say("down loop-in");
    robot.all(&["wait 50", "up loop-in"]);
    robot.wait(ms - 50);
    robot.all(&["down loop-out", "wait 50", "up loop-out"]);
    let deck = robot.deck();
    assert_eq!(deck.loop_beats(), Some(0.0), "{}", deck.at("/deck"));
    deck
}

/// Touches a key of the row under the waveform. The waveform itself also shows the size of the loop.
fn touch_key(robot: &mut Robot, name: &str) {
    let word = robot.state().words().into_iter().find(|w| w.text == name && (405.0..435.0).contains(&w.y));
    robot.touch(&word.unwrap_or_else(|| panic!("no key {name} in the row")));
}

fn length(deck: &Seen) -> f64 {
    deck.number("/deck/loop/end") - deck.number("/deck/loop/start")
}

// C1.
#[test]
fn play_counts_when_the_button_goes_down() {
    let mut robot = Robot::loaded(20);
    robot.all(&["down play", "wait 100"]);
    assert!(robot.deck().plays());
    robot.all(&["up play", "wait 100"]);
    assert!(robot.deck().plays());
    robot.all(&["down play", "wait 100"]);
    assert_eq!(robot.deck().text("/deck/state"), "paused");
}

// C1, engine/SPEC.md: Cue goes back while it plays, sets the point when paused, and plays for as long as it is held.
#[test]
fn cue_goes_back_then_plays_while_it_is_held() {
    let mut robot = Robot::playing(20);
    robot.all(&["tap quantize", "tap play", "wait 200", "tap cue", "wait 200"]);
    let point = robot.deck().number("/deck/cue");
    assert!(point > 0.5, "the cue point is set where the deck stands");
    robot.all(&["tap play", "wait 1500", "tap cue", "wait 200"]);
    let deck = robot.deck();
    assert_eq!(deck.text("/deck/state"), "paused");
    assert!(near(deck.place(), point, 0.001));
    robot.all(&["down cue", "wait 700"]);
    let place = robot.deck().place();
    assert!(near(place, point + 0.7, 0.05), "held, it plays: {place}");
    robot.all(&["up cue", "wait 200"]);
    let deck = robot.deck();
    assert!(!deck.plays() && near(deck.place(), point, 0.001), "let go, it goes back: {}", deck.at("/deck"));
}

// C2. The deck answers a moment later, so quick presses count from what the last one asked for.
#[test]
fn a_switch_that_is_pressed_quickly_counts_every_press() {
    let mut robot = Robot::playing(20);
    for (button, path) in [("quantize", "/deck/quantize"), ("key-lock", "/deck/key_lock"), ("slip", "/deck/slip")] {
        for gap in [0, 100, 383, 417] {
            for presses in [2, 3] {
                robot.wait(420);
                let old = robot.deck().yes(path);
                for _ in 0..presses {
                    press(&mut robot, button);
                    robot.wait(gap);
                }
                robot.wait(420);
                let new = robot.deck().yes(path);
                assert_eq!(new, old ^ (presses % 2 == 1), "{button}: {presses} presses, {gap} ms apart");
            }
        }
    }
}

// C2, C1: the switches never touch the music.
#[test]
fn the_switches_leave_the_music_alone() {
    let mut robot = Robot::playing(20);
    let mut music = Music::listen(&mut robot);
    for button in ["quantize", "key-lock", "slip"] {
        for _ in 0..2 {
            music.during(&mut robot, &[&format!("tap {button}"), "wait 500"]);
        }
    }
}

// C3.
#[test]
fn loop_out_makes_the_loop_and_later_leaves_it() {
    let mut robot = Robot::playing(20);
    robot.all(&["tap loop-in", "wait 2000", "tap loop-out", "wait 600"]);
    assert!(robot.deck().loop_beats().is_some());
    robot.all(&["tap loop-out", "wait 100"]);
    assert_eq!(robot.deck().loop_beats(), None);
}

// C3: 500 ms.
#[test]
fn loop_out_that_bounces_doesnt_leave_the_loop() {
    for (gap, stays) in [(0, true), (100, true), (483, true), (517, false)] {
        let mut robot = Robot::playing(20);
        robot.all(&["tap loop-in", "wait 2000"]);
        press(&mut robot, "loop-out");
        robot.wait(gap);
        press(&mut robot, "loop-out");
        robot.wait(300);
        let deck = robot.deck();
        assert_eq!(deck.loop_beats().is_some(), stays, "pressed again after {gap} ms: {}", deck.at("/deck/loop"));
    }
}

// C3: the 500 ms count from the loop that this button made, not from another one.
#[test]
fn a_loop_that_another_button_made_can_be_left_at_once() {
    let mut robot = Robot::playing(20);
    robot.all(&["down four", "wait 100"]);
    assert_eq!(robot.deck().loop_beats(), Some(4.0));
    robot.all(&["up four", "down loop-out", "wait 100"]);
    assert_eq!(robot.deck().loop_beats(), None);
}

// C4.
#[test]
fn four_and_eight_start_a_loop_and_then_halve_and_double_it() {
    let mut robot = Robot::playing(20);
    robot.all(&["tap four", "wait 100"]);
    let start = robot.deck().number("/deck/loop/start");
    assert_eq!(robot.deck().loop_beats(), Some(4.0));
    let mut step = |button: &str, size: f64| {
        robot.all(&[&format!("tap {button}"), "wait 200"]);
        let deck = robot.deck();
        assert_eq!(deck.loop_beats(), Some(size), "after {button}");
        assert!(near(deck.number("/deck/loop/start"), start, 0.0005), "the start moved after {button}");
        assert!(deck.plays());
    };
    for size in [2.0, 1.0, 0.5, 0.25, 0.125, 0.0625, 0.03125, 0.03125, 0.03125] {
        step("four", size);
    }
    for size in [0.0625, 0.125, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 64.0, 64.0] {
        step("eight", size);
    }
    robot.all(&["tap loop-out", "wait 100", "tap eight", "wait 100"]);
    assert_eq!(robot.deck().loop_beats(), Some(8.0));
}

// C4: quick presses.
#[test]
fn four_pressed_quickly_never_goes_below_the_smallest_loop() {
    let mut robot = Robot::playing(20);
    robot.say("tap four");
    for _ in 0..12 {
        press(&mut robot, "four");
        robot.wait(20);
    }
    robot.wait(300);
    assert_eq!(robot.deck().loop_beats(), Some(0.03125));
    for _ in 0..15 {
        press(&mut robot, "eight");
        robot.wait(20);
    }
    robot.wait(300);
    assert_eq!(robot.deck().loop_beats(), Some(64.0));
}

// C4: a loop without a number of beats.
#[test]
fn four_and_eight_halve_and_double_a_loop_without_a_number_of_beats() {
    let mut robot = Robot::playing(20);
    let old = loop_of_seconds(&mut robot, 1300);
    robot.all(&["tap four", "wait 200"]);
    let half = robot.deck();
    assert!(near(length(&half), length(&old) / 2.0, 0.001), "{} from {}", length(&half), length(&old));
    robot.all(&["tap eight", "wait 200", "tap eight", "wait 200"]);
    let double = robot.deck();
    assert!(near(length(&double), length(&old) * 2.0, 0.001), "{} from {}", length(&double), length(&old));
    assert_eq!(double.at("/deck/loop/start"), old.at("/deck/loop/start"));
}

// C5.
#[test]
fn a_key_of_a_loop_size_starts_changes_and_leaves_the_loop() {
    let mut robot = Robot::playing(20);
    robot.touch_text("loop");
    robot.wait(50);
    assert_eq!(robot.state().text("/open"), "loops");
    for (name, size) in SIZES {
        robot.wait(300);
        touch_key(&mut robot, name);
        robot.wait(100);
        assert_eq!(robot.deck().loop_beats(), Some(size), "the key {name}");
        touch_key(&mut robot, name);
        robot.wait(100);
        assert_eq!(robot.deck().loop_beats(), None, "the key {name} once more");
    }
    touch_key(&mut robot, "4");
    robot.wait(100);
    let start = robot.deck().number("/deck/loop/start");
    for (name, size) in [("32", 32.0), ("1/4", 0.25), ("16", 16.0), ("1", 1.0), ("1/2", 0.5), ("8", 8.0)] {
        touch_key(&mut robot, name);
        robot.wait(200);
        let deck = robot.deck();
        assert_eq!(deck.loop_beats(), Some(size), "from another size to {name}");
        assert!(near(deck.number("/deck/loop/start"), start, 0.0005), "the start stays");
    }
    assert_eq!(robot.state().text("/open"), "loops", "the row stays open");
}

// C5: "When that can't give the size, it leaves the loop and starts a new one."
#[test]
fn a_key_of_a_loop_size_replaces_a_loop_without_a_number_of_beats() {
    let mut robot = Robot::playing(20);
    robot.wait(4000);
    let old = loop_of_seconds(&mut robot, 1300);
    robot.all(&["wait 600", "loop 2", "wait 200"]);
    let deck = robot.deck();
    assert_eq!(deck.loop_beats(), Some(2.0));
    assert_ne!(deck.at("/deck/loop/start"), old.at("/deck/loop/start"), "a new loop starts where the track is now");
    assert!(deck.plays());
}

// C5: three beats, made with Loop in and Loop out, never become 4 by doubling.
#[test]
fn a_key_of_a_loop_size_replaces_a_loop_of_three_beats() {
    let mut robot = Robot::playing(20);
    let beat = {
        let deck = robot.deck();
        deck.place() / deck.beat()
    };
    robot.say("down loop-in");
    robot.wait((beat * 3000.0) as u32);
    robot.all(&["up loop-in", "tap loop-out", "wait 200"]);
    assert_eq!(robot.deck().loop_beats(), Some(3.0));
    robot.all(&["wait 1000", "loop 4", "wait 200"]);
    assert_eq!(robot.deck().loop_beats(), Some(4.0));
}

// C6.
#[test]
fn a_key_of_a_jump_jumps_and_the_two_buttons_jump_as_far_from_then_on() {
    let mut robot = Robot::loaded(20);
    // Far enough from the start to jump back too.
    robot.all(&["jump 32", "wait 200", "jump 32", "wait 200", "jump 4", "wait 200"]);
    let mut at = 68.0;
    let mut step = |robot: &mut Robot, order: &str, beats: f64| {
        robot.all(&[order, "wait 200"]);
        at += beats;
        let beat = robot.deck().beat();
        assert!(near(beat, at, 0.01), "{order}: on beat {beat}, not on {at}");
    };
    step(&mut robot, "tap jump-ahead", 4.0);
    step(&mut robot, "tap jump-ahead", 4.0);
    step(&mut robot, "tap jump-back", -4.0);
    for size in [1.0, 16.0, 32.0, 4.0] {
        step(&mut robot, &format!("jump {size}"), size);
        assert_eq!(robot.state().number("/deck/jump"), size);
        step(&mut robot, "tap jump-ahead", size);
        step(&mut robot, "tap jump-back", -size);
        step(&mut robot, &format!("jump -{size}"), -size);
        step(&mut robot, "tap jump-back", -size);
        step(&mut robot, "tap jump-ahead", size);
    }
}

// C6.
#[test]
fn the_jump_buttons_begin_with_four_beats() {
    let mut robot = Robot::loaded(20);
    assert_eq!(robot.state().number("/deck/jump"), 4.0);
    robot.all(&["tap jump-ahead", "wait 200"]);
    assert!(near(robot.deck().beat(), 4.0, 0.01));
}

// C6, by touch: on both sides of the number stands a key.
#[test]
fn the_keys_of_the_jump_row_stand_on_both_sides_of_their_number() {
    let mut robot = Robot::loaded(20);
    robot.all(&["jump 32", "wait 200"]);
    robot.touch_text("jump");
    let seen = robot.state();
    assert_eq!(seen.text("/open"), "jumps");
    let number =
        seen.words().into_iter().find(|w| w.text == "16" && w.y > 380.0 && w.y < 450.0).expect("16 in the row");
    let (x, y) = number.middle();
    robot.finger(x + 90.0, y);
    robot.wait(200);
    assert!(near(robot.deck().beat(), 48.0, 0.01), "{}", robot.deck().beat());
    robot.finger(x - 90.0, y);
    robot.wait(200);
    assert!(near(robot.deck().beat(), 32.0, 0.01), "{}", robot.deck().beat());
    robot.all(&["tap jump-back", "wait 200"]);
    assert!(near(robot.deck().beat(), 16.0, 0.01));
}

// C6: the beat goes on after a jump while it plays.
#[test]
fn a_jump_while_it_plays_stays_in_time() {
    let mut robot = Robot::playing(20);
    let old = robot.deck();
    robot.all(&["tap jump-ahead", "wait 940"]);
    let new = robot.deck();
    let beats = (new.time() - old.time()) * old.beat() / old.place();
    assert!(new.plays() && near(new.beat() - old.beat(), 4.0 + beats, 0.01), "{} to {}", old.beat(), new.beat());
}

// C7.
#[test]
fn push_makes_it_two_percent_slower_or_faster_while_it_is_held() {
    let mut robot = Robot::playing(20);
    let mut is = |orders: &[&str], much: f64| {
        robot.all(orders);
        let now = speed(&mut robot);
        assert!(near(now, much, 0.0005), "after {orders:?}: {now}");
        assert_eq!(robot.deck().number("/deck/tempo"), 0.0, "the tempo that is set stays");
    };
    is(&["down push-back"], 0.98);
    is(&["up push-back"], 1.0);
    is(&["down push-on"], 1.02);
    is(&["up push-on"], 1.0);
    // With both down the last one counts, and then the other one again.
    is(&["down push-back", "wait 50", "down push-on"], 1.02);
    is(&["up push-on"], 0.98);
    is(&["down push-on"], 1.02);
    is(&["up push-back"], 1.02);
    is(&["down push-back"], 0.98);
    is(&["up push-back"], 1.02);
    is(&["up push-on"], 1.0);
}

// C7, C8: at another tempo too.
#[test]
fn push_counts_from_the_tempo_that_is_set() {
    let mut robot = Robot::playing(20);
    robot.all(&["tempo 10", "down push-on"]);
    let now = speed(&mut robot);
    // 2% of the track or 2% of the tempo: the SPEC doesn't say which.
    assert!((1.1195..=1.1225).contains(&now), "{now}");
    robot.say("up push-on");
    assert!(near(speed(&mut robot), 1.1, 0.0005));
}

// C8: the slider.
#[test]
fn the_tempo_stays_within_sixteen_percent() {
    let mut robot = Robot::playing(20);
    for (asked, gets) in
        [(16.0, 16.0), (16.5, 16.0), (90.0, 16.0), (-16.0, -16.0), (-16.5, -16.0), (-99.0, -16.0), (3.0, 3.0)]
    {
        robot.say(&format!("tempo {asked}"));
        let now = speed(&mut robot);
        assert!(near(now, 1.0 + gets / 100.0, 0.0005), "asked for {asked}%: {now}");
        assert!(near(robot.deck().number("/deck/tempo"), gets / 100.0, 0.00001));
    }
}

// C9. Faster than recorded, so that the test is shorter.
#[test]
fn a_loop_in_that_waits_for_more_than_64_beats_is_forgotten() {
    let mut robot = Robot::loaded(20);
    robot.all(&["tap key-lock", "tempo 16", "jump 32", "wait 200", "tap loop-in", "tap play", "wait 200"]);
    while robot.deck().beat() < 32.0 + 63.5 {
        assert!(!robot.deck().at("/deck/mark").is_null(), "forgotten on beat {}", robot.deck().beat());
        robot.wait(200);
    }
    robot.wait(1500);
    let deck = robot.deck();
    assert!(deck.at("/deck/mark").is_null() && deck.plays(), "{}", deck.at("/deck"));
    robot.all(&["tap loop-out", "wait 200"]);
    assert_eq!(robot.deck().loop_beats(), None, "a Loop out by mistake throws nothing back");
}

// C10.
#[test]
fn without_beats_the_sizes_and_the_jumps_do_nothing() {
    let folder = folder_with("no_beats_presses", &[("steady.wav", &STEADY)]);
    let mut robot = Robot::start(&["--folder", &folder]);
    robot.wait(300);
    robot.load_chosen();
    robot.all(&["tap play", "wait 2000"]);
    assert!(!robot.deck().yes("/deck/has_beats"), "a steady tone has no beats");
    let mut music = Music::listen(&mut robot);
    for order in
        ["loop 4", "loop 0.25", "jump 4", "jump -16", "tap jump-ahead", "tap jump-back", "tap four", "tap eight"]
    {
        music.during(&mut robot, &[order, "wait 100"]);
        assert_eq!(robot.deck().loop_beats(), None, "{order}");
    }
    // With a loop on, the two buttons still halve and double it.
    robot.all(&["down loop-in", "wait 1000", "up loop-in", "tap loop-out", "wait 200"]);
    let old = robot.deck();
    assert_eq!(old.loop_beats(), Some(0.0), "{}", old.at("/deck"));
    robot.all(&["tap four", "wait 200"]);
    assert!(near(length(&robot.deck()), length(&old) / 2.0, 0.001));
    robot.all(&["tap eight", "wait 200", "tap eight", "wait 200"]);
    assert!(near(length(&robot.deck()), length(&old) * 2.0, 0.001));
}

// C10 the other way round: beats that were found make all of it work.
#[test]
fn with_beats_that_were_found_the_sizes_and_the_jumps_work() {
    let folder = folder_with("found_beats_presses", &[("kicks.wav", &KICKS)]);
    let mut robot = Robot::start(&["--folder", &folder]);
    robot.wait(300);
    robot.load_chosen();
    robot.all(&["tap play", "wait 1000"]);
    assert!(robot.deck().yes("/deck/has_beats"), "{}", robot.deck().at("/deck"));
    robot.all(&["tap four", "wait 100"]);
    assert_eq!(robot.deck().loop_beats(), Some(4.0));
}

// P1, P4: the drawing stands still, and the buttons and the music don't notice.
#[test]
fn presses_work_while_the_drawing_stands_still() {
    let mut robot = Robot::playing(20);
    let mut music = Music::listen(&mut robot);
    music.during(&mut robot, &["freeze 3000", "wait 500", "wait 500"]);
    robot.all(&["down play", "wait 100"]);
    assert!(!robot.deck().plays());
    robot.all(&["up play", "tap play", "wait 200", "tap four", "wait 200"]);
    let deck = robot.deck();
    assert!(deck.plays() && deck.loop_beats() == Some(4.0));
}
