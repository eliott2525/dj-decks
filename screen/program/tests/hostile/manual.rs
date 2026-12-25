//! What the manual of the CDJ-3000 promises for one deck, page by page, for the functions of version 1. A test that is
//! ignored shows a difference that nobody decided.
use crate::robot::Robot;
use crate::sounds::{folder, put, text, wav};

fn on(songs: u32) -> Robot {
    Robot::playing(songs)
}

fn board(robot: &mut Robot) {
    robot.all(&["board plug", "wait 1500"]);
}

/// Page 13: the endings of the files that a CDJ plays.
#[test]
#[ignore = "shows a fault: a file that ends in .fla is not in the list"]
fn every_ending_of_the_manual_is_music() {
    let dir = folder("endings");
    let endings = ["mp3", "m4a", "aac", "mp4", "wav", "aif", "aiff", "flac", "fla"];
    for ending in endings {
        put(&dir, &format!("song {ending}.{ending}"), &wav(1.0));
    }
    let mut robot = Robot::start(&["--folder", &text(&dir)]);
    robot.wait(300);
    robot.lists();
    let titles: Vec<String> = robot.walk().iter().map(|song| song["title"].to_string()).collect();
    let missing: Vec<_> = endings.iter().filter(|e| !titles.contains(&format!("\"song {e}\""))).collect();
    assert!(missing.is_empty(), "these are no songs: {missing:?}");
}

/// Page 46: a finger on the whole track during pause. The manual plays from there. SPEC W16 stands still there, and Play
/// goes on from the finger.
#[test]
fn a_finger_on_the_whole_track_moves_a_paused_deck() {
    let mut robot = on(5);
    robot.all(&["tap play", "wait 200"]);
    robot.finger(640.0, 690.0);
    robot.wait(200);
    let seen = robot.state();
    let half = seen.number("/deck/length") / 2.0;
    assert!((seen.place() - half).abs() < 25.0, "{} of {}", seen.place(), seen.number("/deck/length"));
    let place = seen.place();
    robot.all(&["tap play", "wait 500"]);
    let after = robot.deck();
    assert!(after.plays() && (after.place() - place - 0.5).abs() < 0.1, "{} {}", place, after.place());
}

/// Pages 46 and 64: the same finger, with slip on. The deck was paused with slip, so a Play goes back to where the track
/// would have been, and the finger did nothing.
#[test]
fn a_finger_on_the_whole_track_counts_with_slip_too() {
    let mut robot = on(5);
    robot.all(&["tap slip", "wait 200", "tap play", "wait 200"]);
    let y = 690.0;
    robot.finger(900.0, y);
    robot.wait(300);
    let place = robot.deck().place();
    robot.all(&["tap play", "wait 500"]);
    let after = robot.deck();
    assert!(after.plays(), "{}", after.at("/deck"));
    assert!(
        (after.place() - place - 0.5).abs() < 0.1,
        "the finger put it at {place}, and it plays at {}",
        after.place()
    );
}

/// Pages 62 and 64: the other ways to another place, on a deck that was paused with slip. Cue and a load end slip for this
/// pause. A jump takes the track along that goes on in secret, so Play stays in time.
#[test]
fn a_pause_in_slip_and_then_cue_or_a_jump_or_a_load() {
    let paused = || {
        let mut robot = on(5);
        robot.all(&["tap slip", "wait 2000", "tap play", "wait 200"]);
        robot
    };
    let mut robot = paused();
    robot.all(&["tap cue", "wait 1000"]);
    let cue = robot.deck().number("/deck/cue");
    robot.all(&["tap play", "wait 500"]);
    let after = robot.deck();
    assert!(after.plays() && (after.place() - cue - 0.5).abs() < 0.1, "{cue} {}", after.place());

    let mut robot = paused();
    let before = robot.deck();
    robot.all(&["jump 8", "wait 1000", "tap play", "wait 500"]);
    let after = robot.deck();
    let beats = after.beat() - before.beat();
    let far = after.place() - before.place() - (after.time() - before.time());
    let jump = 8.0 * (after.place() - before.place()) / beats;
    // 0.2 seconds had gone by in secret already.
    assert!((far - jump - 0.2).abs() < 0.1, "{far} {jump}");

    let mut robot = paused();
    robot.load_chosen();
    robot.all(&["tap play", "wait 500"]);
    let after = robot.deck();
    assert!(after.plays() && (after.place() - 0.5).abs() < 0.1 && !after.yes("/deck/slip"), "{}", after.place());
}

/// Page 49, Frame Search: the hand on the record moves a deck that stands still, and Cue makes a cue point there.
#[test]
fn the_record_moves_a_paused_deck() {
    the_wheel_moves_a_paused_deck(true);
}

/// Pages 49 and 51: the edge does it too, which is how a DJ puts a cue point exactly on the kick. SPEC rule 85 of the
/// engine says that it does nothing.
#[test]
fn the_edge_moves_a_paused_deck() {
    the_wheel_moves_a_paused_deck(false);
}

fn the_wheel_moves_a_paused_deck(top: bool) {
    let mut robot = on(5);
    robot.all(&["tap play", "wait 200"]);
    board(&mut robot);
    let before = robot.deck().place();
    if top {
        robot.all(&["board down hand", "wait 50"]);
    }
    robot.all(&["board wheel 0.5", "wait 500", "board wheel 0", "wait 300"]);
    if top {
        robot.all(&["board up hand", "wait 300"]);
    }
    let after = robot.deck();
    assert_eq!(after.text("/deck/state"), "paused");
    assert!(after.place() > before + 0.01, "from {before} to {}", after.place());
    robot.all(&["tap quantize", "wait 100", "tap cue", "wait 200"]);
    let seen = robot.deck();
    assert!((seen.number("/deck/cue") - after.place()).abs() < 0.002, "{} {}", seen.at("/deck/cue"), after.place());
}

/// Page 47: the tempo stays while songs come and go, and 0 is exactly the speed of the file.
#[test]
fn the_tempo_stays_with_the_slider() {
    let mut robot = on(5);
    board(&mut robot);
    robot.all(&["board tempo 80", "wait 300"]);
    let tempo = robot.deck().number("/deck/tempo");
    assert!(tempo.abs() > 0.05, "{tempo}");
    robot.all(&["tap play", "wait 200"]);
    robot.load_chosen();
    assert_eq!(robot.deck().number("/deck/tempo"), tempo);
    robot.all(&["board tempo 50", "wait 300"]);
    assert_eq!(robot.deck().number("/deck/tempo"), 0.0);
}

/// Page 47: each step of the slider is 0.05% at ±10. Ours must be at least as fine, or two songs can't be matched.
#[test]
fn the_slider_is_fine_enough() {
    let mut robot = on(5);
    board(&mut robot);
    let mut all = Vec::new();
    for step in 0..40 {
        robot.all(&[&format!("board tempo {}", 70.0 + f64::from(step) * 0.25), "wait 150"]);
        all.push(robot.deck().number("/deck/tempo"));
    }
    for two in all.windows(2) {
        let step = (two[1] - two[0]).abs();
        assert!((0.0004..=0.0012).contains(&step), "a quarter millimetre moves it by {step}: {all:?}");
    }
}

/// Page 51: Loop in during playback sets the cue point, and Cue jumps there and stands still.
#[test]
fn loop_in_is_also_a_cue_point() {
    let mut robot = on(5);
    robot.all(&["wait 2000", "tap loop-in", "wait 2000"]);
    let cue = robot.deck().number("/deck/cue");
    assert!(cue > 1.0);
    robot.all(&["tap cue", "wait 200"]);
    let seen = robot.deck();
    assert_eq!((seen.text("/deck/state"), seen.place()), ("paused", cue));
}

/// Page 54: two loops, one after the other. The start of the first one is not the start of the second.
#[test]
fn a_loop_after_a_loop_begins_where_the_second_press_was() {
    let mut robot = on(5);
    robot.all(&["wait 1000", "tap loop-in", "wait 1900", "tap loop-out", "wait 800", "tap loop-out", "wait 300"]);
    let place = robot.deck().place();
    robot.all(&["wait 2000", "tap loop-out", "wait 300"]);
    assert_eq!(robot.deck().loop_beats(), None, "Loop out without a Loop in does nothing");
    robot.all(&["tap loop-in", "wait 1900", "tap loop-out", "wait 600"]);
    let seen = robot.deck();
    assert!(seen.number("/deck/loop/start") > place + 1.5, "{}", seen.at("/deck"));
}

/// Page 54: a short loop by hand, and out of it again at once. The second press must count: a DJ hears a loop that is wrong
/// and leaves it. SPEC C3 takes it for a worn contact for half a second.
#[test]
fn a_loop_can_be_left_after_half_a_second() {
    let mut robot = on(5);
    robot.all(&["wait 1000", "tap loop-in", "wait 900", "tap loop-out", "wait 460", "tap loop-out", "wait 200"]);
    assert_eq!(robot.deck().loop_beats(), None);
}

/// Page 57, or rather its absence: a loop near the end holds the track.
#[test]
fn a_loop_at_the_very_end_holds_the_track() {
    let mut robot = on(5);
    robot.all(&["tap play", "wait 200"]);
    robot.finger(1147.0, 650.0);
    robot.all(&["wait 200", "jump -4", "wait 200", "tap play", "wait 100", "tap four", "wait 20000"]);
    let seen = robot.deck();
    assert!(seen.plays() && seen.loop_beats().is_some(), "{}", seen.at("/deck"));
}

/// Page 65: loading a track turns slip off. Key lock and quantize stay.
#[test]
fn a_load_turns_slip_off_and_leaves_the_other_switches() {
    let mut robot = on(5);
    robot.all(&["tap slip", "tap quantize", "tap key-lock", "wait 500", "tap play", "wait 200"]);
    robot.load_chosen();
    let seen = robot.deck();
    let is = |name: &str| seen.yes(&format!("/deck/{name}"));
    assert_eq!((is("slip"), is("quantize"), is("key_lock")), (false, false, false));
}

/// Page 64, slip pause: Play goes on where the track would have been.
#[test]
fn slip_pause_goes_on_where_the_track_would_be() {
    let mut robot = on(5);
    let before = robot.deck();
    robot.all(&["tap slip", "wait 500", "tap play", "wait 3000", "tap play", "wait 500"]);
    let after = robot.deck();
    let far = after.place() - before.place() - (after.time() - before.time());
    assert!(after.plays() && far.abs() < 0.02, "{far}");
}

/// Page 64, slip scratch, with a throw that would go before the first frame.
#[test]
fn slip_scratch_comes_back_in_time() {
    let mut robot = on(5);
    board(&mut robot);
    let before = robot.deck();
    robot.all(&["tap slip", "wait 200", "board down hand", "board wheel -4 50", "wait 1500", "board wheel 0 50"]);
    robot.all(&["wait 200", "board up hand", "wait 1500"]);
    let after = robot.deck();
    let far = after.place() - before.place() - (after.time() - before.time());
    assert!(after.plays() && far.abs() < 0.02, "{far}\n{}", after.at("/deck"));
}

/// Page 68: Grid Adjust. The knob held opens it, a turn moves the first beat, Reset brings it back.
#[test]
fn the_first_beat_can_be_moved_and_put_back() {
    let mut robot = on(5);
    let first = robot.state().at("/first").clone();
    robot.all(&["down knob", "wait 700", "up knob", "wait 100", "turn 1", "wait 100"]);
    let seen = robot.state();
    assert_eq!(seen.text("/open"), "grid");
    assert_ne!(seen.at("/first"), &first);
    robot.touch_text("Reset");
    assert_eq!(robot.state().at("/first"), &first);
}

/// Page 47, Master Tempo: with key lock off, the key on the screen moves with the tempo, and with it on it stays.
#[test]
fn key_lock_shows_the_key_that_is_heard() {
    let mut robot = on(5);
    robot.all(&["tempo 6", "wait 200"]);
    let shifted =
        |robot: &mut Robot| robot.state().texts().iter().any(|text| text.contains("+1") || text.contains("+0."));
    let locked = shifted(&mut robot);
    robot.all(&["tap key-lock", "wait 500"]);
    assert!(!locked && shifted(&mut robot), "{:?}", robot.state().texts());
}

/// Page 46: a track that is at its end. Play does nothing there, and Cue goes back.
#[test]
fn at_the_end_cue_goes_back() {
    let mut robot = on(5);
    robot.all(&["tap play", "wait 200"]);
    robot.finger(1147.0, 650.0);
    robot.all(&["wait 200", "tap play", "wait 5000"]);
    let seen = robot.deck();
    assert!(!seen.plays());
    robot.all(&["tap cue", "wait 200"]);
    let seen = robot.deck();
    assert_eq!((seen.place(), seen.text("/deck/state")), (seen.number("/deck/cue"), "paused"));
}

/// Pages 51 and 52: Cue held plays from the cue point. Play pressed meanwhile lets it play on, as on every CDJ.
#[test]
fn cue_held_and_then_play_goes_on() {
    let mut robot = on(5);
    robot.all(&["tap cue", "wait 300", "down cue", "wait 900", "tap play", "wait 100", "up cue", "wait 500"]);
    let seen = robot.deck();
    assert!(seen.plays() && seen.place() - seen.number("/deck/cue") > 1.0, "{}", seen.at("/deck"));
}

/// Page 61: with quantize, a cue point that is set on pause goes to the nearest beat, and stays where it is without.
#[test]
fn a_cue_point_goes_to_the_nearest_beat() {
    for quantize in [true, false] {
        let mut robot = on(5);
        if !quantize {
            robot.say("tap quantize");
        }
        robot.all(&["wait 2137", "tap play", "wait 300"]);
        let stands = robot.deck();
        robot.all(&["tap cue", "wait 300"]);
        let seen = robot.deck();
        let whole = (seen.beat() - seen.beat().round()).abs() < 0.001;
        assert_eq!(whole, quantize, "{}", seen.at("/deck"));
        assert!((seen.beat() - stands.beat()).abs() <= 0.51, "{} {}", stands.beat(), seen.beat());
        assert_eq!(seen.number("/deck/cue"), seen.place());
    }
}

/// Page 64, slip loop: after the loop, the track is where it would have been.
#[test]
fn slip_loop_comes_back_in_time() {
    let mut robot = on(5);
    let before = robot.deck();
    robot.all(&["tap slip", "wait 300", "tap four", "wait 5000", "tap four", "wait 3000", "tap loop-out", "wait 500"]);
    let after = robot.deck();
    let far = after.place() - before.place() - (after.time() - before.time());
    assert!(after.plays() && after.loop_beats().is_none() && far.abs() < 0.02, "{far}\n{}", after.at("/deck"));
}

/// Page 68: Grid Adjust moves the lines by less than a beat too. The knob here moves only which beat is the first.
#[test]
#[ignore = "shows a fault: a grid whose lines lie beside the kick can't be repaired on the player"]
fn the_lines_can_be_moved_by_less_than_a_beat() {
    let mut robot = on(5);
    robot.all(&["tap play", "wait 300"]);
    let before = robot.deck().beat();
    robot.all(&["down knob", "wait 700", "up knob", "wait 100", "turn 1", "wait 300"]);
    let after = robot.deck().beat();
    assert!((after - before).abs() > 0.0001, "the beats stay where they were");
}

/// Version 1, "Search and load": the finished player has the board and the screen, and no keyboard. A song is on the deck,
/// and the DJ needs the next one. No button of the board and no place on the screen opens the list or the search.
#[test]
#[ignore = "shows a fault: without a keyboard nobody gets to the list, and it waits for the owner how it should open"]
fn the_list_opens_without_a_keyboard() {
    let mut robot = on(5);
    board(&mut robot);
    let there = |robot: &mut Robot| robot.state().screen() != "wave";
    let mut opens = Vec::new();
    for button in ["knob", "loop-in", "loop-out", "four", "eight", "jump-back", "jump-ahead", "cue", "play"] {
        robot.all(&[&format!("board tap {button}"), "wait 50"]);
        if there(&mut robot) {
            opens.push(button.to_owned());
            robot.all(&["tap waveform", "wait 50"]);
        }
    }
    for y in (20..720).step_by(40) {
        for x in (20..1280).step_by(40) {
            robot.finger(f64::from(x), f64::from(y));
            if there(&mut robot) {
                opens.push(format!("{x} {y}"));
                robot.all(&["tap waveform", "wait 50"]);
            }
        }
    }
    assert!(!opens.is_empty(), "no button of the board and none of 576 places on the screen");
}
