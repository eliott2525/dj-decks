//! Pretended wheels whose way is known, and what the tool says about them. Only the hands and the wheel are made up: the
//! board's rules, its messages, their reader and the player's rules are the real ones.
use board_message::{Button::Hand, Message};
use board_tapes::{Line, Stage, Tape};
use deck_board::{Feel, Micros};
use std::{fs, path::PathBuf};
use wheel_check::{Check, Mark, Report, Seen, Watch, pretend, pushes, run, sheet, speeds, still_enough};

const MS: Micros = 1000;
/// One turn in exactly 0.4 s, in steps a second.
const TURN: i32 = 40_960;

fn stage() -> Stage {
    let mut stage = Stage::new(3);
    stage.wheel(true, 0);
    stage
}

fn done(mut stage: Stage, until: Micros) -> Tape {
    stage.run(until);
    stage.finish("a test", "")
}

fn seen(tape: &Tape) -> Seen {
    Watch::tape(&tape.lines, Feel::default())
}

fn report(check: Check, tape: &Tape) -> Report {
    check.report(&tape.lines, &Feel::default())
}

/// The mark of the line that holds this text.
fn mark(report: &Report, text: &str) -> Mark {
    let found = report.lines.iter().find(|(_, line)| line.contains(text));
    found.unwrap_or_else(|| panic!("nothing says '{text}':\n{report}")).0
}

fn near(a: f64, b: f64, off: f64) {
    assert!((a - b).abs() <= off, "{a} is not {b}, give or take {off}");
}

/// One turn to the right in 0.4 s with a hand on the top.
fn one_turn(speed: i32) -> Stage {
    let mut stage = stage();
    stage.contact(Hand, true, 150 * MS, 0);
    stage.spin(speed, 200 * MS);
    stage.spin(0, 600 * MS);
    stage.contact(Hand, false, 650 * MS, 0);
    stage
}

#[test]
fn a_known_turn_is_16384_steps_and_1_8_seconds_of_music() {
    let tape = done(one_turn(TURN), 800 * MS);
    let seen = seen(&tape);
    let way = seen.points.last().unwrap().place - seen.points[0].place;
    assert!((way - 16_384).abs() <= 4, "{way} steps");
    assert_eq!(seen.touches.len(), 1);
    near(seen.touches[0].gone, 1.8, 0.001);
    assert!(!seen.touches[0].thrown && !seen.held_before && seen.breaks == 0, "{seen:?}");
    assert_eq!(seen.faults, [""; 0]);
    // Before the hand came, the sensor trembled. That is a step or two at the edge.
    assert!(seen.nudges.iter().map(|(_, by)| by.abs()).sum::<f64>() < Feel::default().at_the_edge(4.0));
    // The clock of the board: down at 150 ms, up at 650 ms. The board looks each 0.1 ms, and waits until a contact holds.
    near((seen.touches[0].up.unwrap() - seen.touches[0].down) as f64 / 1000.0, 500.0, 12.0);

    let report = report(Check::Turns(1), &tape);
    assert_eq!(report.worst(), Mark::Good, "{report}");
    assert!(report.simulated && report.to_string().contains("SIMULATED"), "{report}");
    mark(&report, "It counts up when you turn to the right.");
    mark(&report, "and 16384 were due");
    mark(&report, "none is missing");
}

#[test]
fn the_same_turn_at_the_edge_is_a_twentieth_of_it() {
    let mut stage = stage();
    stage.spin(TURN, 200 * MS);
    stage.spin(0, 600 * MS);
    let seen = seen(&done(stage, 800 * MS));
    assert!(seen.touches.is_empty());
    near(seen.nudges.iter().map(|(_, by)| by).sum(), 0.09, 0.000_1);
}

#[test]
fn other_numbers_of_the_player_count() {
    let tape = done(one_turn(TURN), 800 * MS);
    let feel = Feel { turn: 0.9, ..Feel::default() };
    near(Watch::tape(&tape.lines, feel).touches[0].gone, 0.9, 0.001);
    assert_eq!(Check::Turns(1).report(&tape.lines, &feel).worst(), Mark::Good);
    // A sensor of 4,096 steps on a player that knows 16,384.
    let quarter = Feel { steps: 4096.0, ..Feel::default() };
    assert_eq!(Check::Turns(1).report(&tape.lines, &quarter).worst(), Mark::Wrong);
}

#[test]
fn a_wheel_that_counts_the_wrong_way_is_found() {
    let report = report(Check::Turns(1), &done(one_turn(-TURN), 800 * MS));
    assert_eq!(mark(&report, "WHEEL_COUNTS_BACKWARDS"), Mark::Wrong);
    // The constant exists, and where the report says.
    let pins = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../board/watch/src/pins.rs");
    assert!(fs::read_to_string(pins).unwrap().contains("pub const WHEEL_COUNTS_BACKWARDS: bool"));
    // The length of the turn is right, whichever way.
    assert_eq!(mark(&report, "and 16384 were due"), Mark::Good);
}

#[test]
fn a_turn_that_is_missing_is_wrong() {
    let one = done(one_turn(TURN), 800 * MS);
    assert_eq!(mark(&report(Check::Turns(2), &one), "and 32768 were due"), Mark::Wrong);
    let still = done(stage(), 800 * MS);
    assert_eq!(mark(&report(Check::Turns(1), &still), "hardly turned"), Mark::Wrong);
    // 5.6 degrees too far.
    let far = done(one_turn(TURN + TURN / 64), 800 * MS);
    assert_eq!(mark(&report(Check::Turns(1), &far), "were due"), Mark::Wrong);
}

#[test]
fn lost_messages_are_counted_and_the_turn_stays_right() {
    let mut stage = one_turn(TURN);
    stage.lose(300 * MS, 340 * MS);
    stage.lose(400 * MS, 403 * MS);
    let tape = done(stage, 800 * MS);
    let whole = done(one_turn(TURN), 800 * MS);
    let messages = |tape: &Tape| tape.lines.iter().filter(|(_, line)| matches!(line, Line::Message(_))).count() as u32;
    let missing = messages(&whole) - messages(&tape);
    assert!((40..=46).contains(&missing), "{missing}");
    let seen = seen(&tape);
    assert_eq!(seen.points.iter().map(|point| point.lost).sum::<u32>(), missing);
    assert_eq!(seen.points.iter().map(|point| point.fresh).filter(|fresh| *fresh).count(), 1);
    near(seen.touches[0].gone, 1.8, 0.001);
    let report = report(Check::Turns(1), &tape);
    assert_eq!(mark(&report, &format!("{missing} of ")), Mark::Look);
    assert_eq!(report.worst(), Mark::Look, "{report}");
}

#[test]
fn a_message_that_comes_twice_is_one_point() {
    let mut tape = done(one_turn(TURN), 800 * MS);
    let once = seen(&tape);
    let at = tape.lines.iter().position(|(at, line)| *at > 300 * MS && matches!(line, Line::Message(_))).unwrap();
    let again = tape.lines[at].clone();
    tape.lines.insert(at, again);
    assert_eq!(seen(&tape).points, once.points);
}

#[test]
fn the_brake_of_a_cdj_is_measured() {
    for from in [5.0, -5.0] {
        let mut stage = stage();
        stage.contact(Hand, true, 150 * MS, 0);
        stage.spin(pretend::speed(from), 200 * MS);
        stage.contact(Hand, false, 300 * MS, 0);
        // From 3 to 1.5 in 0.17 s, as in Pioneer's service manual.
        let end = pretend::runs_out(&mut stage, from, 1.5 / 0.17, 300 * MS);
        let seen = seen(&done(stage, end + 300 * MS));
        let feel = Feel::default();
        let speeds = speeds(&seen.points, &feel);
        assert!(seen.touches[0].thrown);
        let run = run(&seen.points, &speeds, &feel, seen.touches[0].up.unwrap(), Micros::MAX).unwrap();
        near(run.speed, from, 0.3);
        near(run.fast.unwrap(), 0.17, 0.004);
        near(run.slow.unwrap(), 0.17 / 1.5, 0.004);
        // Evenly from 5 to 0 in 0.57 s. The release is felt a little later, and it counts until 0.15.
        near(run.stops.unwrap(), 0.55, 0.03);
        assert_eq!(run.turns.signum(), from.signum());
        near(run.turns.abs(), 5.0 / 1.8 * 0.567 / 2.0, 0.08);
    }
}

#[test]
fn a_hand_that_catches_the_wheel_ends_the_measurement() {
    let mut stage = stage();
    stage.contact(Hand, true, 150 * MS, 0);
    stage.spin(pretend::speed(5.0), 200 * MS);
    stage.contact(Hand, false, 300 * MS, 0);
    stage.spin(pretend::speed(2.0), 400 * MS);
    stage.contact(Hand, true, 420 * MS, 0);
    stage.spin(0, 420 * MS);
    stage.contact(Hand, false, 600 * MS, 0);
    let seen = seen(&done(stage, 800 * MS));
    let feel = Feel::default();
    let speeds = speeds(&seen.points, &feel);
    let run = run(&seen.points, &speeds, &feel, seen.touches[0].up.unwrap(), seen.touches[1].down).unwrap();
    assert_eq!((run.fast, run.slow, run.stops), (None, None, None));
}

#[test]
fn a_gentle_release_is_no_throw() {
    let gentle = |speed: f64| {
        let mut stage = stage();
        stage.contact(Hand, true, 150 * MS, 0);
        stage.spin(pretend::speed(speed), 200 * MS);
        stage.contact(Hand, false, 300 * MS, 0);
        let end = pretend::runs_out(&mut stage, speed, 1.5 / 0.17, 300 * MS);
        report(Check::Touch(1), &done(stage, end + 200 * MS))
    };
    assert_eq!(mark(&gentle(-1.0), "0 of 1 releases counted as a throw"), Mark::Good);
    assert_eq!(mark(&gentle(-2.0), "1 of 1 releases counted as a throw"), Mark::Wrong);
}

#[test]
fn a_touch_that_flickers_is_told() {
    let mut stage = stage();
    for (down, at) in [(true, 200), (false, 400), (true, 430), (false, 700)] {
        stage.contact(Hand, down, at * MS, 0);
    }
    let report = report(Check::Touch(1), &done(stage, 900 * MS));
    assert_eq!(mark(&report, "2 touches came, and 1 were due"), Mark::Wrong);
    assert_eq!(mark(&report, "The shortest pause"), Mark::Look);
    assert_eq!(mark(&report, "The shortest touch"), Mark::Good);
}

#[test]
fn a_wheel_at_rest_is_not_wrong() {
    let tape = done(stage(), 3000 * MS);
    let report = report(Check::Rest, &tape);
    assert!(report.worst() < Mark::Wrong, "{report}");
    let least = still_enough(&tape.lines, &Feel::default()).unwrap();
    // The pretended sensor trembles by 4 steps to both sides.
    assert!((1..=8).contains(&least), "{least}");
    for still in 0..=10 {
        let feel = Feel { still: f64::from(still), ..Feel::default() };
        assert_eq!(Watch::tape(&tape.lines, feel).nudges.is_empty(), still >= least, "{still}");
    }
}

#[test]
fn a_wheel_that_creeps_is_told() {
    // 20 steps a second, for 3 seconds.
    let mut stage = stage();
    stage.spin(20, 200 * MS);
    let tape = done(stage, 3200 * MS);
    let report = report(Check::Rest, &tape);
    assert_eq!(mark(&report, "So it creeps"), Mark::Look);
    assert_eq!(mark(&report, "The player would push the track"), Mark::Wrong);
    // It went 60 steps, all in one direction.
    let least = still_enough(&tape.lines, &Feel::default()).unwrap();
    assert!((56..=62).contains(&least), "{least}");
}

#[test]
fn a_hand_before_the_start_is_told() {
    let mut stage = stage();
    stage.contact(Hand, true, 0, 0);
    stage.contact(Hand, false, 500 * MS, 0);
    let report = report(Check::Touch(1), &done(stage, 700 * MS));
    assert_eq!(mark(&report, "before the start"), Mark::Wrong);
}

#[test]
fn a_sensor_that_is_away_is_told() {
    let mut stage = one_turn(TURN);
    stage.wheel(false, 300 * MS);
    stage.wheel(true, 350 * MS);
    let tape = done(stage, 800 * MS);
    let two = seen(&tape);
    assert_eq!((two.breaks, two.points.iter().filter(|point| point.fresh).count()), (1, 2));
    assert_eq!(mark(&report(Check::Turns(1), &tape), "was away 1 time"), Mark::Wrong);

    let mut none = Stage::new(3);
    none.contact(Hand, true, 200 * MS, 0);
    assert_eq!(mark(&report(Check::Look, &done(none, 500 * MS)), "No wheel answered"), Mark::Wrong);
    assert_eq!(mark(&Check::Rest.report(&[], &Feel::default()), "No wheel answered"), Mark::Wrong);
}

#[test]
fn pushes_are_counted() {
    let mut stage = stage();
    let mut at = 200 * MS;
    for push in [2.0, 1.0, -2.0] {
        stage.spin(pretend::speed(push), at);
        at = pretend::runs_out(&mut stage, push, 1.5 / 0.17, at + 100 * MS) + 200 * MS;
    }
    let tape = done(stage, at);
    let (seen, feel) = (seen(&tape), Feel::default());
    let found = pushes(&seen, &speeds(&seen.points, &feel), &feel);
    assert_eq!(found.len(), 3, "{found:?}");
    for (push, due) in found.iter().zip([2.0, 1.0, -2.0]) {
        near(push.speed, due, 0.1);
        assert_eq!(push.turns.signum(), due.signum());
    }
    assert_eq!(report(Check::Edge(3), &tape).worst(), Mark::Good);
    assert_eq!(mark(&report(Check::Edge(4), &tape), "and 4 were due"), Mark::Look);
}

/// What the program writes for its own pretended hands is right, and says that they are pretended.
#[test]
fn each_pretended_recording_passes_its_own_check() {
    for check in Check::ALL.into_iter().chain([Check::Look]) {
        let tape = pretend::tape(check);
        assert!(tape.simulated);
        assert_eq!(Tape::read(&tape.write()).as_ref(), Ok(&tape));
        let report = report(check, &tape);
        assert!(report.simulated);
        // A sensor that trembles can push the track by a step or two.
        let best = if check == Check::Rest { Mark::Look } else { Mark::Good };
        assert!(report.worst() <= best, "{report}");
    }
    let throws = report(Check::Throw(10), &pretend::tape(Check::Throw(10)));
    mark(&throws, "So it brakes evenly.");
}

/// Old recordings, with boards that hang, start again, lose messages and go round with their clocks.
#[test]
fn all_recordings_of_the_board_can_be_measured() {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../board/recordings");
    let mut many = 0;
    for file in fs::read_dir(folder).unwrap().map(|file| file.unwrap().path()) {
        if file.extension().is_none_or(|end| end != "tape") {
            continue;
        }
        many += 1;
        let tape = Tape::read(&fs::read_to_string(&file).unwrap()).unwrap();
        let seen = seen(&tape);
        // The clock never goes back, not even when the one of the board goes round.
        assert!(seen.points.windows(2).all(|two| two[0].at < two[1].at), "{file:?}");
        for check in Check::ALL.into_iter().chain([Check::Look]) {
            assert!(!report(check, &tape).lines.is_empty());
        }
        // Without its first messages, and from the middle of a turn.
        for from in [1, 7, tape.lines.len() / 2] {
            Check::Look.report(&tape.lines[from.min(tape.lines.len())..], &Feel::default());
        }
    }
    assert_eq!(many, 16);
}

/// A damaged message is told, and doesn't end the program.
#[test]
fn a_damaged_message_ends_nothing() {
    let mut tape = done(one_turn(TURN), 800 * MS);
    for i in (0..tape.lines.len()).step_by(37) {
        if let Line::Message(bytes) = &mut tape.lines[i].1 {
            bytes[i % 64] ^= 0x40;
        }
    }
    let readable = tape.lines.iter().filter(|(_, line)| matches!(line, Line::Message(b) if Message::read(b).is_ok()));
    assert!(readable.count() > 0);
    for check in Check::ALL {
        report(check, &tape);
    }
}

/// The two files beside the program are what it makes now. `WHEEL_FILES=write` makes them again.
#[test]
fn the_files_are_what_the_program_makes_now() {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let empty = sheet(&Check::ALL.map(|check| (check, None)));
    for (name, text) in [("known-turn.tape", pretend::tape(Check::Turns(1)).write()), ("WORKSHEET.md", empty)] {
        if std::env::var_os("WHEEL_FILES").is_some() {
            fs::write(folder.join(name), &text).unwrap();
        }
        let is = fs::read_to_string(folder.join(name)).unwrap_or_default();
        assert!(is == text, "{name} is old: run `WHEEL_FILES=write cargo test -p wheel-check`");
    }
}
