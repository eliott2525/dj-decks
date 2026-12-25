//! The waveform screen: W2, W6, W9 to W15, P2.

use crate::files::{KICKS, STEADY, folder_with};
use crate::robot::{GREEN, Music, ORANGE, Robot};

/// The keys of the row that is open under the waveform.
fn row_of_keys(robot: &mut Robot) -> Vec<crate::robot::Word> {
    robot.state().words().into_iter().filter(|w| (405.0..435.0).contains(&w.y)).collect()
}

/// The key of the music as the waveform screen shows it, under the word Key.
fn shown_key(robot: &mut Robot) -> crate::robot::Word {
    robot.state().words().into_iter().find(|w| w.x > 1130.0 && (665.0..690.0).contains(&w.y)).expect("a key")
}

fn hold_knob(robot: &mut Robot, ms: u32) {
    robot.all(&["down knob", &format!("wait {ms}"), "up knob", "wait 50"]);
}

// W2.
#[test]
fn the_knob_goes_through_the_ten_widths() {
    let mut robot = Robot::playing(20);
    let mut music = Music::listen(&mut robot);
    assert_eq!(robot.state().number("/width"), 33.0);
    let mut is = |order: &str, width: f64| {
        music.during(&mut robot, &[order, "wait 500"]);
        assert_eq!(robot.state().number("/width"), width, "after {order}");
    };
    for width in [24.0, 16.0, 12.0, 8.0, 6.0, 4.0, 3.0, 2.0, 2.0] {
        is("turn 1", width);
    }
    for width in [3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 33.0, 48.0, 48.0] {
        is("turn -1", width);
    }
    is("turn 1", 33.0);
    is("turn 30", 2.0);
    is("turn -30", 48.0);
}

// W9.
#[test]
fn one_row_of_keys_is_open_at_a_time() {
    let mut robot = Robot::playing(20);
    let mut is = |touch: &str, open: &str| {
        if touch.starts_with("tap") {
            robot.say(touch)
        } else {
            robot.touch_text(touch);
            robot.state()
        };
        robot.wait(50);
        assert_eq!(robot.state().text("/open"), open, "after {touch}");
        assert_eq!(robot.state().screen(), "wave");
    };
    is("loop", "loops");
    is("jump", "jumps");
    is("loop", "loops");
    is("loop", "nothing");
    is("jump", "jumps");
    is("tap back", "nothing");
    is("loop", "loops");
    is("tap back", "nothing");
}

// W9.
#[test]
fn another_track_closes_the_row() {
    let mut robot = Robot::loaded(20);
    robot.touch_text("loop");
    assert_eq!(robot.state().text("/open"), "loops");
    robot.lists();
    robot.say("turn 1");
    robot.load_chosen();
    assert_eq!(robot.state().text("/open"), "nothing");
}

// W10: 600 ms.
#[test]
fn the_knob_held_for_600_ms_opens_grid_and_closes_it_again() {
    let mut robot = Robot::loaded(20);
    hold_knob(&mut robot, 560);
    assert_eq!(robot.state().text("/open"), "nothing");
    robot.all(&["down knob", "wait 640"]);
    assert_eq!(robot.state().text("/open"), "grid", "it opens while the knob is still down");
    // The rest of a long hold does nothing more.
    robot.all(&["wait 2000", "up knob", "wait 50"]);
    assert_eq!(robot.state().text("/open"), "grid");
    hold_knob(&mut robot, 560);
    assert_eq!(robot.state().text("/open"), "grid");
    hold_knob(&mut robot, 640);
    assert_eq!(robot.state().text("/open"), "nothing");
}

// W10.
#[test]
fn in_grid_the_knob_moves_the_red_marks_and_reset_puts_them_back() {
    let mut robot = Robot::playing(20);
    let mut music = Music::listen(&mut robot);
    let old = robot.state().count("/first");
    let width = robot.state().number("/width");
    hold_knob(&mut robot, 650);
    let bar = |by: i64| (old + by).rem_euclid(4);
    let mut moved = 0;
    for steps in [1, 1, -1, 1, 1, 1, -1, -1, -1, -1, -1] {
        music.during(&mut robot, &[&format!("turn {steps}"), "wait 50"]);
        moved += steps;
        assert_eq!(robot.state().count("/first").rem_euclid(4), bar(moved), "{moved} beats away");
    }
    music.during(&mut robot, &["turn 2", "wait 50"]);
    assert_eq!(robot.state().number("/width"), width, "the knob doesn't zoom here");
    // The keys do the same by touch.
    let keys: Vec<_> = robot.state().words().into_iter().filter(|w| w.text == "1 beat").collect();
    assert_eq!(keys.len(), 2);
    let here = robot.state().count("/first");
    robot.touch(&keys[1]);
    assert_eq!((robot.state().count("/first") - here).rem_euclid(4), 1);
    robot.touch(&keys[0]);
    robot.touch(&keys[0]);
    assert_eq!((robot.state().count("/first") - here).rem_euclid(4), 3);
    robot.touch_text("Reset");
    assert_eq!(robot.state().count("/first").rem_euclid(4), bar(0));
    music.goes_on(&mut robot);
}

// W10: "It counts until another track is loaded."
#[test]
fn moved_red_marks_stay_until_another_track_is_loaded() {
    let mut robot = Robot::loaded(20);
    let old = robot.state().count("/first");
    hold_knob(&mut robot, 650);
    robot.all(&["turn 1", "wait 50"]);
    let moved = robot.state().count("/first");
    assert_ne!(moved, old);
    hold_knob(&mut robot, 650);
    robot.all(&["tap browse", "wait 400", "tap waveform", "tap play", "wait 500", "tap play", "wait 100"]);
    assert_eq!(robot.state().count("/first"), moved);
    robot.lists();
    robot.say("turn 1");
    robot.load_chosen();
    robot.lists();
    robot.say("turn -1");
    robot.load_chosen();
    assert_eq!(robot.state().count("/first"), old);
}

// W10, D8: nobody knows the bars.
#[test]
fn without_bars_the_first_turn_puts_a_red_mark_on_the_nearest_beat() {
    let folder = folder_with("grid_without_bars", &[("kicks.wav", &KICKS), ("other.wav", &STEADY)]);
    let mut robot = Robot::start(&["--folder", &folder]);
    robot.wait(300);
    robot.load_chosen();
    assert!(robot.deck().yes("/deck/has_beats"));
    assert!(robot.state().at("/first").is_null());
    for (jumps, turn) in [(6, "turn 1"), (3, "turn -1")] {
        for _ in 0..jumps {
            robot.all(&["jump 1", "wait 200"]);
        }
        let now = robot.deck().beat();
        hold_knob(&mut robot, 650);
        robot.all(&[turn, "wait 50"]);
        let first = robot.state().number("/first");
        let off = (first - now + 2.0).rem_euclid(4.0) - 2.0;
        assert!(off.abs() <= 0.51, "{turn}: a red mark on {first}, and now is {now}");
        robot.touch_text("Reset");
        assert!(robot.state().at("/first").is_null(), "Reset takes them away again");
        hold_knob(&mut robot, 650);
    }
}

// W11.
#[test]
fn without_beats_the_keys_are_faint_and_do_nothing() {
    let folder = folder_with("no_beats_keys", &[("steady.wav", &STEADY)]);
    let mut robot = Robot::start(&["--folder", &folder]);
    robot.wait(300);
    robot.load_chosen();
    robot.all(&["tap play", "wait 3000"]);
    let mut music = Music::listen(&mut robot);
    for (key, open, many) in [("loop", "loops", 8), ("jump", "jumps", 4)] {
        robot.touch_text(key);
        assert_eq!(robot.state().text("/open"), open);
        let keys = row_of_keys(&mut robot);
        assert_eq!(keys.len(), many, "{keys:?}");
        for word in keys {
            assert!(word.is_faint(), "{word:?}");
            let (x, y) = word.middle();
            for x in [x - 90.0, x, x + 90.0] {
                robot.finger(x, y);
                music.goes_on(&mut robot);
                assert!(robot.deck().at("/deck/loop").is_null());
            }
        }
        robot.say("tap back");
    }
    hold_knob(&mut robot, 650);
    robot.all(&["turn 2", "wait 100"]);
    assert!(robot.state().at("/first").is_null());
    music.goes_on(&mut robot);
}

// W12, L9.
#[test]
fn a_touch_on_the_track_opens_the_details() {
    let mut robot = Robot::playing(20);
    robot.finger(500.0, 40.0);
    let seen = robot.state();
    assert_eq!((seen.screen(), seen.text("/open")), ("wave", "details"));
    for word in ["BPM", "Key", "Length", "Genre", "Album", "Added"] {
        assert!(seen.says(word), "{word}");
    }
    robot.say("tap back");
    assert_eq!(robot.state().text("/open"), "nothing");
}

// W13.
#[test]
fn the_time_is_what_is_left_at_the_tempo_that_is_set() {
    let mut robot = Robot::playing(20);
    for tempo in [0.0, 10.0, -8.0] {
        robot.all(&[&format!("tempo {tempo}"), "wait 200"]);
        for (word, touch) in [("Remain", true), ("Time", true)] {
            let seen = robot.state();
            let speed = 1.0 + tempo / 100.0;
            let whole = if word == "Time" { seen.place() } else { seen.number("/deck/length") - seen.place() };
            assert!(seen.says(word), "{:?}", seen.texts());
            assert!(
                (seen.clock() - whole / speed).abs() < 0.02,
                "{word} at {tempo}%: {} for {}",
                seen.clock(),
                whole / speed
            );
            if touch {
                robot.touch_text(word);
            }
        }
    }
}

// W13: orange with less than 30 seconds left, and only while it plays.
#[test]
fn the_time_turns_orange_for_the_last_30_seconds() {
    let mut robot = Robot::loaded(20);
    let orange =
        |robot: &mut Robot| robot.state().words().into_iter().find(|w| w.size > 60.0).expect("a time").colour == ORANGE;
    let left = |robot: &mut Robot| robot.deck().number("/deck/length") - robot.deck().place();
    while left(&mut robot) > 55.0 {
        robot.all(&["jump 16", "wait 200"]);
    }
    while left(&mut robot) > 32.0 {
        robot.all(&["jump 1", "wait 200"]);
    }
    robot.all(&["tap play", "wait 100"]);
    while left(&mut robot) > 30.1 {
        assert!(!orange(&mut robot), "{} s", left(&mut robot));
        robot.wait(50);
    }
    robot.wait(250);
    assert!(orange(&mut robot), "{} s", left(&mut robot));
    robot.all(&["tap play", "wait 200"]);
    assert!(!orange(&mut robot), "paused");
    // At the tempo that is set: slower, the same music lasts longer.
    robot.all(&["tap play", "tempo -10", "wait 200"]);
    assert!(!orange(&mut robot), "{} s of music last longer at -10%", left(&mut robot));
}

// W14.
#[test]
fn with_key_lock_off_the_key_shows_how_far_it_moved() {
    let mut robot = Robot::playing(20);
    let plain = shown_key(&mut robot).text;
    robot.all(&["tempo 6", "wait 200"]);
    assert_eq!(shown_key(&mut robot).text, plain, "with key lock the key stays");
    robot.all(&["tap key-lock", "wait 500"]);
    // 12 half tones are twice as fast.
    for (tempo, moved) in [(6.0, "+1.0"), (2.4, "+0.4"), (-6.0, "−1.1"), (16.0, "+2.6"), (-16.0, "−3.0"), (0.0, "")]
    {
        robot.all(&[&format!("tempo {tempo}"), "wait 200"]);
        let shown = shown_key(&mut robot).text.replace('-', "−");
        assert_eq!(shown, format!("{plain}{moved}"), "at {tempo}%");
    }
    robot.all(&["tempo 6", "tap key-lock", "wait 500"]);
    assert_eq!(shown_key(&mut robot).text, plain);
}

// W15.
#[test]
fn a_key_that_goes_well_with_the_other_player_is_green() {
    let mut robot = Robot::playing(20);
    let own = shown_key(&mut robot).text;
    let (number, letter) = own.split_at(own.len() - 1);
    let number: i64 = number.parse().expect("a number in the key");
    for (by, green) in [(0, true), (1, true), (11, true), (2, false), (6, false)] {
        let key = format!("{}{letter}", (number - 1 + by) % 12 + 1);
        robot.all(&[&format!("other 2 30 125 {key} playing master"), "wait 200"]);
        assert_eq!(shown_key(&mut robot).colour == GREEN, green, "{own} beside {key}");
    }
    assert!(robot.state().says("Player 2"));
    robot.all(&["other none", "wait 200"]);
    assert!(!robot.state().says("Player 2"));
}

// W9, W10: Grid and the rows close each other, and leaving the screen forgets nothing of the music.
#[test]
fn grid_closes_a_row_and_a_row_closes_grid() {
    let mut robot = Robot::playing(20);
    let mut music = Music::listen(&mut robot);
    robot.touch_text("loop");
    hold_knob(&mut robot, 650);
    assert_eq!(robot.state().text("/open"), "grid");
    robot.touch_text("jump");
    assert_eq!(robot.state().text("/open"), "jumps");
    hold_knob(&mut robot, 650);
    robot.say("tap back");
    assert_eq!(robot.state().text("/open"), "nothing");
    music.goes_on(&mut robot);
}

// P2, P4: after the drawing stood still, the next picture shows what is true then.
#[test]
fn after_a_standstill_the_picture_shows_the_present() {
    let mut robot = Robot::playing(20);
    robot.all(&["freeze 2000", "wait 2100"]);
    let seen = robot.state();
    let left = seen.number("/deck/length") - seen.place();
    assert!((seen.clock() - left).abs() < 0.02, "{} on the screen, {left} on the deck", seen.clock());
}
