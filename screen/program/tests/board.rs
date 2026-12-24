//! The button board and the real player: pretended hands and recordings go through the real rules of the board, its real
//! messages, the real `Reader` and the real deck. The deck plays made-up songs, on a sound card that only counts.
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

fn deck(robot: &mut Robot) -> Value {
    robot.answer("state")["deck"].clone()
}

fn place(robot: &mut Robot) -> f64 {
    deck(robot)["place"].as_f64().expect("a place")
}

/// Browse has no button on the board yet, so the robot taps it. The rest is done on the board.
const PLUG: &str = "wait 100, board plug, wait 150";
const LOAD: &str = "tap browse, wait 400, board tap knob, wait 200";

/// A robot with a board, and a song that is loaded and paused.
fn loaded(args: &str) -> Robot {
    let mut robot = robot(args);
    let state = say(&mut robot, &format!("{PLUG}, {LOAD}, state"));
    assert_eq!((&state["screen"], &state["deck"]["state"]), (&"wave".into(), &"paused".into()), "{state}");
    assert_eq!((&state["board"]["is"], &state["board"]["simulated"]), (&"here".into(), &true.into()), "{state}");
    robot
}

#[test]
fn cue_plays_as_long_as_the_finger_is_down() {
    let mut robot = loaded("");
    // A cue point that isn't the start: Play, Pause, Cue.
    say(&mut robot, "board tap play, wait 940, board tap play, wait 100, board tap cue, wait 100");
    let cue = deck(&mut robot)["cue"].as_f64().unwrap();
    assert!((cue - 1.0).abs() < 0.03, "{cue}");
    let state = say(&mut robot, "board down cue, wait 500, state");
    assert_eq!((&state["deck"]["state"], &state["board"]["held"]), (&"previewing".into(), &"cue".into()));
    let state = say(&mut robot, "board up cue, wait 50, state");
    assert_eq!((&state["deck"]["state"], &state["deck"]["place"]), (&"paused".into(), &cue.into()));
    // Play while Cue is held, and the track plays on without the finger.
    let state = say(&mut robot, "board down cue, wait 200, board tap play, wait 50, board up cue, wait 300, state");
    assert_eq!(state["deck"]["state"], "playing");
}

#[test]
fn search_and_load_with_the_knob() {
    let mut robot = robot("");
    say(&mut robot, &format!("{PLUG}, tap browse, wait 400"));
    let list = say(&mut robot, "board turn 7 10, wait 50, state")["list"].clone();
    assert_eq!(list["chosen"], 7, "{list}");
    let list = say(&mut robot, "board turn -3 10, wait 50, state")["list"].clone();
    assert_eq!(list["chosen"], 4, "{list}");
    let title = list["song"]["title"].clone();
    // The push comes down on the song, and it is loaded when the finger lets go (rule L8).
    assert_eq!(say(&mut robot, "board down knob, wait 100, state")["deck"]["state"], "empty");
    let state = say(&mut robot, "board up knob, wait 200, state");
    assert_eq!((&state["screen"], &state["deck"]["state"]), (&"wave".into(), &"paused".into()));
    assert_eq!(state["deck"]["track"]["title"], title);
    // The search takes the same knob.
    let state = say(&mut robot, "tap search, wait 100, board turn 2, wait 50, state");
    assert_eq!(state["screen"], "search");
}

#[test]
fn a_track_that_plays_is_only_replaced_after_a_hold_and_a_yes() {
    let mut robot = loaded("");
    let before = say(&mut robot, "board tap play, wait 500, state")["deck"]["load"].clone();
    // A tap loads nothing.
    let state = say(&mut robot, "tap browse, wait 200, board turn 3, board tap knob, wait 300, state");
    assert_eq!((&state["question"], &state["deck"]["load"]), (&Value::Null, &before), "{state}");
    // Held for 350 ms, it asks. A turn goes to Cancel, and a push takes it.
    let state = say(&mut robot, "board down knob, wait 500, board up knob, wait 400, state");
    assert_eq!(state["question"]["load"], true, "{state}");
    let state = say(&mut robot, "board turn -1, wait 50, board tap knob, wait 300, state");
    assert_eq!((&state["question"], &state["deck"]["load"]), (&Value::Null, &before), "{state}");
    assert_eq!(state["deck"]["state"], "playing");
    // Again, and yes.
    let state = say(&mut robot, "board down knob, wait 500, board up knob, wait 400, board tap knob, wait 400, state");
    assert_ne!(state["deck"]["load"], before, "{state}");
}

#[test]
fn the_loop_keys_and_the_jumps() {
    let mut robot = loaded("");
    let beats = |state: &Value| state["deck"]["loop"]["beats"].as_f64();
    say(&mut robot, "board tap play, wait 1000");
    for (key, size) in [("four", 4.0), ("four", 2.0), ("eight", 4.0), ("eight", 8.0)] {
        let state = say(&mut robot, &format!("board tap {key}, wait 700, state"));
        assert_eq!(beats(&state), Some(size), "after {key}");
    }
    assert_eq!(beats(&say(&mut robot, "board tap loop-out, wait 100, state")), None);
    assert_eq!(beats(&say(&mut robot, "board tap eight, wait 100, state")), Some(8.0));
    say(&mut robot, "board tap loop-out, wait 100");
    // By hand: In, Out, Exit.
    let state = say(&mut robot, "board tap loop-in, wait 1500, board tap loop-out, wait 100, state");
    assert!(state["deck"]["loop"].is_object(), "{state}");
    assert_eq!(beats(&say(&mut robot, "wait 600, board tap loop-out, wait 100, state")), None);
    let before = deck(&mut robot)["beat"].as_f64().unwrap();
    let after = say(&mut robot, "board tap jump-ahead, wait 100, state")["deck"]["beat"].as_f64().unwrap();
    assert!((4.0..5.0).contains(&(after - before)), "{before} {after}");
}

#[test]
fn the_slider_sets_the_tempo() {
    let mut robot = loaded("");
    let tempo =
        |robot: &mut Robot, to: u32| say(robot, &format!("board tempo {to}, wait 100, state"))["deck"]["tempo"].clone();
    assert_eq!(tempo(&mut robot, 100), 0.1);
    assert_eq!(tempo(&mut robot, 0), -0.1);
    assert_eq!(tempo(&mut robot, 50), 0.0);
    let part = tempo(&mut robot, 75).as_f64().unwrap();
    assert!((part - 0.05).abs() < 0.001, "{part}");
    // After the cable was out, the tempo waits until the slider moves. It never jumps.
    let state = say(&mut robot, "board unplug, wait 100, board tempo 20, board plug, wait 300, state");
    assert_eq!((&state["board"]["is"], &state["deck"]["tempo"]), (&"here".into(), &part.into()), "{state}");
    assert!(tempo(&mut robot, 25).as_f64().unwrap() < -0.04);
}

#[test]
fn a_hand_on_the_wheel_scratches_the_track() {
    let mut robot = loaded("");
    say(&mut robot, "board tap play, wait 3000");
    let before = place(&mut robot);
    // On a hand that lies still, the track stands still.
    let state = say(&mut robot, "board down hand, wait 200, state");
    assert_eq!(state["deck"]["hand"], true, "{state}");
    let held = place(&mut robot);
    assert!((held - before).abs() < 0.03, "{before} {held}");
    say(&mut robot, "wait 500");
    assert!((place(&mut robot) - held).abs() < 0.001);
    // Half a turn back in half a second, and it is 0.9 seconds of music earlier. Then the same way forwards.
    say(&mut robot, "board wheel -1, wait 500, board wheel 0, wait 100");
    let back = place(&mut robot);
    assert!((back - (held - 0.9)).abs() < 0.005, "{held} {back}");
    say(&mut robot, "board wheel 2, wait 250, board wheel 0, wait 100");
    assert!((place(&mut robot) - held).abs() < 0.005);
    // The hand leaves, and the track plays on.
    say(&mut robot, "board up hand, wait 1000");
    let after = place(&mut robot);
    assert!((after - held - 1.0).abs() < 0.03, "{held} {after}");
    let state = say(&mut robot, "state");
    assert_eq!((&state["deck"]["state"], &state["deck"]["hand"]), (&"playing".into(), &false.into()));
    assert_eq!(state["sound"]["late_hands"], 0);
}

#[test]
fn a_throw_goes_on_with_the_wheel_and_ends_with_it() {
    let mut robot = loaded("");
    say(&mut robot, "board tap play, wait 8000");
    say(&mut robot, "board down hand, wait 100, board wheel -3 20, wait 50, board up hand, wait 20");
    let left = place(&mut robot);
    // The hand is gone, and the record still turns backwards at 5.4 times its speed.
    let state = say(&mut robot, "wait 100, state");
    assert_eq!(state["deck"]["hand"], true, "{state}");
    assert!((place(&mut robot) - (left - 0.54)).abs() < 0.03);
    // The brake stops it. The track plays on, and what the wheel does last moves nothing.
    let state = say(&mut robot, "board wheel 0 300, wait 100, state");
    assert_eq!((&state["deck"]["state"], &state["deck"]["hand"]), (&"playing".into(), &false.into()), "{state}");
    let before = place(&mut robot);
    say(&mut robot, "wait 1000");
    assert!((place(&mut robot) - before - 1.0).abs() < 0.001);
}

#[test]
fn the_edge_moves_the_beat_and_nothing_else() {
    let mut robot = loaded("");
    say(&mut robot, "board tap play, wait 2000");
    let before = place(&mut robot);
    // A quarter turn is 22.5 ms, fast or slow, and it plays on at its own tempo.
    let state = say(&mut robot, "board wheel 0.5, wait 500, board wheel 0, wait 500, state");
    let after = place(&mut robot);
    assert!((after - before - 1.0 - 0.0225).abs() < 0.001, "{before} {after}");
    assert_eq!((&state["deck"]["tempo"], &state["deck"]["hand"]), (&0.0.into(), &false.into()));
    say(&mut robot, "board wheel -1, wait 250, board wheel 0, wait 750");
    assert!((place(&mut robot) - after - 1.0 + 0.0225).abs() < 0.001);
}

#[test]
fn the_cable_comes_out_while_cue_and_the_wheel_are_held() {
    let mut robot = loaded("");
    let state = say(&mut robot, "board down cue, wait 300, state");
    assert_eq!(state["deck"]["state"], "previewing");
    let state = say(&mut robot, "board unplug, wait 60, state");
    assert_eq!((&state["deck"]["state"], &state["deck"]["place"]), (&"paused".into(), &0.0.into()), "{state}");
    assert_eq!((&state["board"]["is"], &state["board"]["held"]), (&"gone".into(), &"none".into()));
    assert_eq!(state["fault"], "The buttons don’t answer");
    // It comes back with the finger still on Cue: nothing starts until it was pressed again.
    let state = say(&mut robot, "board plug, wait 500, state");
    assert_eq!((&state["deck"]["state"], &state["board"]["is"]), (&"paused".into(), &"here".into()), "{state}");
    assert_eq!(state["fault"], Value::Null);
    let state = say(&mut robot, "board up cue, wait 50, board down cue, wait 200, state");
    assert_eq!(state["deck"]["state"], "previewing");
    say(&mut robot, "board up cue, wait 50");

    // A track that was started with Play plays on. A hand that held it is gone.
    say(&mut robot, "board tap play, wait 1000, board down hand, wait 300");
    let held = place(&mut robot);
    let state = say(&mut robot, "board unplug, wait 1000, state");
    assert_eq!((&state["deck"]["state"], &state["deck"]["hand"]), (&"playing".into(), &false.into()), "{state}");
    assert!((place(&mut robot) - held - 1.0).abs() < 0.05);
}

#[test]
fn the_cable_comes_out_during_a_throw() {
    let mut robot = loaded("");
    say(
        &mut robot,
        "board tap play, wait 5000, board down hand, wait 50, board wheel -4, wait 100, board up hand, wait 50",
    );
    assert_eq!(deck(&mut robot)["hand"], true);
    let state = say(&mut robot, "board unplug, wait 100, state");
    assert_eq!((&state["deck"]["state"], &state["deck"]["hand"]), (&"playing".into(), &false.into()), "{state}");
}

#[test]
fn what_another_keyboard_holds_stays_down() {
    // The keys of the robot stand for a keyboard. Cue is held there, and the board goes away.
    let mut robot = loaded("");
    let state = say(&mut robot, "down cue, wait 200, board down play, wait 20, board unplug, wait 100, state");
    assert_ne!(state["deck"]["state"], "paused", "{state}");
    let mut robot = loaded("");
    let state = say(&mut robot, "down cue, wait 200, board unplug, wait 100, state");
    assert_eq!(state["deck"]["state"], "previewing", "{state}");
}

#[test]
fn the_sensor_of_the_wheel_comes_loose() {
    let mut robot = loaded("");
    say(&mut robot, "board tap play, wait 1000, board down hand, wait 200");
    let state = say(&mut robot, "board wheel off, wait 50, state");
    assert_eq!((&state["deck"]["hand"], &state["deck"]["state"]), (&false.into(), &"playing".into()), "{state}");
    assert_eq!(state["fault"], "The wheel doesn’t answer");
    // The words go away after 4 seconds, and the buttons work all the time.
    let state = say(&mut robot, "board tap play, wait 4100, state");
    assert_eq!((&state["deck"]["state"], &state["fault"]), (&"paused".into(), &Value::Null), "{state}");
}

#[test]
fn a_board_that_hangs_lets_go_and_comes_back() {
    let mut robot = loaded("");
    let state = say(&mut robot, "board down cue, wait 300, board hang, wait 80, state");
    assert_eq!(state["deck"]["state"], "previewing", "for 100 ms nobody can know");
    let state = say(&mut robot, "wait 80, state");
    assert_eq!((&state["deck"]["state"], &state["board"]["why"]), (&"paused".into(), &"silent".into()), "{state}");
    let state = say(&mut robot, "board up cue, board start, wait 200, board tap play, wait 100, state");
    assert_eq!((&state["deck"]["state"], &state["board"]["is"]), (&"playing".into(), &"here".into()), "{state}");
}

#[test]
fn the_lights_show_the_deck_and_not_the_finger() {
    let mut robot = loaded("");
    let lights = |robot: &mut Robot| {
        let board = robot.answer("state")["board"].clone();
        (board["lights"].as_str().unwrap().to_owned(), board["blinks"].as_str().unwrap().to_owned())
    };
    let words = |on: &str, blinks: &str| (on.to_owned(), blinks.to_owned());
    // Paused on the cue point.
    assert_eq!(lights(&mut robot), words("cue", "play"));
    say(&mut robot, "board tap play, wait 100");
    assert_eq!(lights(&mut robot), words("play", "none"));
    say(&mut robot, "board tap four, wait 100");
    assert_eq!(lights(&mut robot), words("play+loop-in+loop-out+four+eight", "none"));
    // Paused somewhere else: Cue would make a new point here.
    say(&mut robot, "board tap loop-out, wait 100, board tap play, wait 100");
    assert_eq!(lights(&mut robot), words("none", "play+cue"));
    // The board heard them. When the player says nothing for half a second, it shows that by itself.
    let state = say(&mut robot, "board tap play, wait 100, state");
    assert_eq!(state["board"]["shines"], "play", "{state}");
    assert!(state["board"]["round_trip_us"].is_number(), "{state}");
}

#[test]
fn a_fault_shows_on_each_screen() {
    let mut robot = loaded("");
    let shows = |robot: &mut Robot| {
        let state = robot.answer("state");
        let words = state["fault"].clone();
        words.is_string() && state["said"].as_array().unwrap().iter().any(|said| said["text"] == words)
    };
    say(&mut robot, "board unplug, wait 100");
    for screen in ["waveform", "browse", "search"] {
        say(&mut robot, &format!("tap {screen}, wait 100"));
        assert!(shows(&mut robot), "on {screen}");
    }
    // Also with nothing on the deck.
    let mut robot = robot_with_a_board();
    say(&mut robot, "board unplug, wait 100");
    assert!(shows(&mut robot));
}

fn robot_with_a_board() -> Robot {
    let mut robot = robot("");
    say(&mut robot, PLUG);
    robot
}

#[test]
fn a_window_without_a_board_says_nothing_about_it() {
    let mut robot = robot("");
    let state = say(&mut robot, "wait 1000, state");
    assert_eq!((&state["fault"], &state["board"]), (&Value::Null, &Value::Null));
}

#[test]
fn the_same_hands_give_the_same_answers() {
    let orders = format!(
        "{PLUG}, {LOAD}, board tap play, wait 777, board down hand, board wheel -2 50, wait 60, board up hand, wait 40, \
         board wheel 0 200, wait 300, freeze 300, board tap eight, wait 500, state"
    );
    let run = || {
        let mut robot = robot("");
        orders.split(',').map(|order| robot.answer(order.trim()).to_string()).collect::<Vec<_>>()
    };
    let (one, two) = (run(), run());
    assert!(one.iter().zip(&two).all(|(a, b)| a == b));
}

fn recording(name: &str) -> String {
    format!("tape {}/../../board/recordings/{name}.tape", env!("CARGO_MANIFEST_DIR"))
}

/// The recordings of the board, played into the real player with a song on the deck. In each of them, the finger taps or
/// holds what its name says.
#[test]
fn the_recordings_play_the_real_deck() {
    // What the deck does after it, and what is on the screen.
    for (name, state, fault) in [
        ("play-tap", "playing", Value::Null),
        ("cue-held", "paused", Value::Null),
        ("cue-then-play", "playing", Value::Null),
        ("eight-unseen", "playing", Value::Null),
        ("nine-unseen", "playing", "Buttons: a press may be lost".into()),
        ("ten-unseen", "paused", "Buttons: a press may be lost".into()),
        ("long-silence", "paused", "Buttons: a press may be lost".into()),
        ("cable-out-while-cue", "paused", Value::Null),
        ("wheel", "paused", Value::Null),
        ("wheel-lost", "playing", "The wheel doesn’t answer".into()),
    ] {
        let mut robot = robot("");
        say(&mut robot, "wait 100, tap browse, wait 400, tap knob, wait 200");
        let title = say(&mut robot, &recording(name));
        assert_eq!(title["simulated"], true, "{title}");
        let told = say(&mut robot, "state");
        assert_eq!((&told["deck"]["state"], &told["fault"]), (&state.into(), &fault), "{name}: {}", told["board"]);
        assert_eq!(told["board"]["held"], "none", "{name}");
        assert_eq!(told["deck"]["hand"], false, "{name}");
    }
}

#[test]
fn a_mistake_in_an_order_changes_nothing() {
    let mut robot = robot("");
    for order in [
        "board",
        "board down",
        "board down quantize",
        "board tap play",
        "board fly",
        "board plug now",
        "board tempo 101",
        "board turn x",
        "tape",
        "tape /nothing/here",
        "board wheel 1000",
    ] {
        let answer = robot.answer(order);
        assert!(answer["ok"] == false && answer["why"].is_string(), "{order}: {answer}");
    }
    say(&mut robot, PLUG);
    // A recording and a pretended board don't go together.
    assert_eq!(robot.answer(&recording("play-tap"))["ok"], false);
}

/// The drawing stands still for 2 seconds, and everything on the board goes on, on the real clock.
#[test]
fn a_drawing_that_stands_still_holds_no_button_up() {
    let mut robot = robot("--clock real");
    say(&mut robot, &format!("wait 500, board plug, wait 200, {LOAD}, wait 500"));
    say(&mut robot, "freeze 2000, wait 50, board tap play, wait 100");
    let told = robot.answer("deck");
    assert_eq!(told["deck"]["state"], "playing", "{told}");
    say(&mut robot, "board tap play, wait 100, board tap cue, wait 100, board down cue, wait 200");
    assert_eq!(robot.answer("deck")["deck"]["state"], "previewing");
    say(&mut robot, "board unplug, wait 100");
    let told = robot.answer("deck");
    assert_eq!((&told["deck"]["state"], &told["board"]["is"]), (&"paused".into(), &"gone".into()), "{told}");
    assert_eq!(robot.answer("state")["frozen"], true);
    let state = say(&mut robot, "wait 1800, state");
    assert_eq!((&state["frozen"], &state["fault"]), (&false.into(), &"The buttons don’t answer".into()), "{state}");
}
