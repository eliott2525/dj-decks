//! Choosing a song, and what is on the deck until it can sound: D1 to D9.

use crate::files::{File, KICKS, STEADY, folder, folder_with, put, text, wav};
use crate::robot::{Music, Robot};

const NO: &str = "This file can't be played";

/// Songs from a slow stick: time passes, and the stick has nothing yet.
fn slow(many: u32) -> Robot {
    let mut robot = Robot::start(&["--songs", &many.to_string(), "--slow"]);
    until(&mut robot, |robot| robot.state().text("/source/is") == "ready");
    robot
}

/// Lets time pass until this is true. With `--slow`, nobody knows how long the shelf takes.
fn until(robot: &mut Robot, there: impl Fn(&mut Robot) -> bool) {
    for _ in 0..2000 {
        if there(robot) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        robot.wait(17);
    }
    panic!("it never came\n{}", robot.story());
}

// D1, D2.
#[test]
fn the_screen_goes_to_the_waveform_at_once_and_says_loading() {
    let mut robot = slow(40);
    robot.lists();
    let song = robot.state().at("/list/song").clone();
    robot.all(&["down knob", "up knob"]);
    let seen = robot.state();
    assert_eq!(seen.screen(), "wave");
    assert!(seen.says("Loading"), "{:?}", seen.texts());
    let title = song["title"].as_str().expect("a title").chars().take(20).collect::<String>();
    assert!(seen.texts().iter().any(|t| t.starts_with(&title)), "the title on top is the new one: {:?}", seen.texts());
    until(&mut robot, |robot| robot.state().track() == song["id"].as_i64());
    let seen = robot.state();
    assert!(!seen.says("Loading") && seen.at("/coming").is_null());
}

// D2, D4.
#[test]
fn the_old_track_plays_on_until_the_new_one_lands_paused_on_its_first_frame() {
    let mut robot = slow(40);
    robot.lists();
    robot.all(&["down knob", "up knob"]);
    until(&mut robot, |robot| robot.deck().track().is_some());
    robot.all(&["tap play", "wait 1000"]);
    let mut music = Music::listen(&mut robot);
    let old = robot.deck().track();
    robot.lists();
    robot.all(&["turn 3", "wait 200"]);
    robot.make_it_ask();
    let new = robot.state().song();
    music.goes_on(&mut robot);
    robot.say("down knob");
    let seen = robot.state();
    assert_eq!((seen.screen(), seen.track(), seen.plays()), ("wave", old, true));
    assert!(seen.says("Loading"));
    music.goes_on(&mut robot);
    robot.say("up knob");
    until(&mut robot, |robot| robot.deck().track() == new);
    robot.wait(1000);
    let seen = robot.state();
    assert_eq!((seen.text("/deck/state"), seen.place()), ("paused", 0.0), "it doesn't start by itself");
    assert_eq!(seen.number("/deck/cue"), 0.0);
}

// D5.
#[test]
fn only_the_newest_choice_counts() {
    let mut robot = slow(40);
    robot.lists();
    // Three choices without any time for the shelf between them: only taps and turns.
    robot.all(&["down knob", "up knob", "tap browse", "wait 310", "turn 1", "down knob", "up knob"]);
    robot.all(&["tap browse", "wait 310", "turn 1", "down knob", "up knob"]);
    robot.say("tap browse");
    let newest = robot.state().song();
    robot.say("tap waveform");
    until(&mut robot, |robot| robot.state().at("/coming").is_null() && robot.deck().track().is_some());
    assert_eq!(robot.deck().track(), newest);
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        robot.wait(100);
        assert_eq!(robot.deck().track(), newest, "an older choice came later");
    }
}

// D7.
#[test]
fn a_prepared_track_brings_everything_at_once() {
    let mut robot = slow(40);
    robot.lists();
    robot.all(&["down knob", "up knob"]);
    until(&mut robot, |robot| robot.deck().track().is_some());
    let seen = robot.state();
    assert!(seen.yes("/deck/has_beats") && seen.yes("/deck/has_wave"), "{}", seen.at("/deck"));
    assert!(!seen.at("/first").is_null(), "and the bars");
}

fn with_a_broken_file(name: &str) -> String {
    let dir = folder(name);
    put(&dir, "a good.wav", &wav(&STEADY));
    put(&dir, "b broken.wav", b"RIFF\x10\x00\x00\x00WAVEnothing in here is sound");
    put(&dir, "c empty.wav", b"");
    let mut other = Vec::new();
    for i in 0..60_000_u32 {
        other.push((i.wrapping_mul(2_654_435_761) >> 13) as u8);
    }
    put(&dir, "d noise.mp3", &other);
    text(&dir)
}

/// `This file can't be played: ` and then this.
fn says_why(robot: &mut Robot, why: &str) -> bool {
    robot.state().texts().iter().any(|text| text.starts_with(NO) && text.ends_with(why))
}

// D3.
#[test]
fn a_file_that_cant_be_opened_leaves_the_old_track_and_says_so_for_four_seconds() {
    let path = with_a_broken_file("broken_load");
    let mut robot = Robot::start(&["--folder", &path]);
    robot.wait(300);
    robot.load_chosen();
    robot.say("wait 500");
    // The real words of the reader come through as a short reason.
    let unknown = "unknown kind of file";
    for (steps, name, why) in [(1, "b broken", unknown), (1, "c empty", unknown), (1, "d noise", unknown)] {
        robot.lists();
        robot.all(&[&format!("turn {steps}"), "wait 100"]);
        assert_eq!(robot.state().text("/list/song/title"), name);
        robot.all(&["down knob", "up knob"]);
        let mut said = None;
        for _ in 0..30 {
            robot.wait(17);
            if says_why(&mut robot, why) {
                said = Some(robot.state().time());
                break;
            }
        }
        let said = said.unwrap_or_else(|| panic!("{name}: {:?}", robot.state().texts()));
        assert_eq!(robot.state().text("/deck/track/title"), "a good", "the old track stays");
        robot.wait(3900);
        assert!(says_why(&mut robot, why), "{name}: gone after {} s", robot.state().time() - said);
        robot.wait(150);
        let seen = robot.state();
        assert!(
            !seen.texts().iter().any(|text| text.starts_with(NO)),
            "{name}: still there after {} s",
            seen.time() - said
        );
        assert!(seen.says("a good"), "the top shows the old track again: {:?}", seen.texts());
    }
}

// D3 while it plays.
#[test]
fn a_file_that_cant_be_opened_never_stops_the_music() {
    let path = with_a_broken_file("broken_while_it_plays");
    let mut robot = Robot::start(&["--folder", &path]);
    robot.wait(300);
    robot.load_chosen();
    robot.all(&["tap play", "wait 500"]);
    let mut music = Music::listen(&mut robot);
    robot.lists();
    robot.all(&["turn 1", "wait 100"]);
    robot.make_it_ask();
    music.during(&mut robot, &["down knob", "up knob", "wait 100", "wait 1000", "wait 4000"]);
    assert_eq!(robot.state().text("/deck/track/title"), "a good");
}

// D8.
#[test]
fn beats_of_a_track_that_nobody_prepared_come_later_without_a_jump_and_without_bars() {
    let path = folder_with("found_beats", &[("kicks.wav", &KICKS)]);
    let mut robot = Robot::start(&["--folder", &path, "--slow"]);
    until(&mut robot, |robot| robot.state().number("/source/songs") == 1.0);
    robot.lists();
    robot.all(&["down knob", "up knob"]);
    until(&mut robot, |robot| robot.deck().track().is_some());
    robot.all(&["down play", "up play", "wait 200"]);
    let mut music = Music::listen(&mut robot);
    for _ in 0..400 {
        if robot.deck().yes("/deck/has_beats") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        music.during(&mut robot, &["wait 50"]);
    }
    music.during(&mut robot, &["wait 500"]);
    let seen = robot.state();
    assert!(seen.yes("/deck/has_beats") && seen.yes("/deck/has_wave"), "{}", seen.at("/deck"));
    let beat = seen.place() / (60.0 / 125.0);
    let off = (seen.beat() - beat + 0.5).rem_euclid(1.0) - 0.5;
    assert!(off.abs() < 0.08, "beat {} at {} s", seen.beat(), seen.place());
    assert!(seen.at("/first").is_null() && seen.at("/deck/first").is_null(), "it never gets bars by itself");
}

// D9.
#[test]
fn a_file_that_is_cut_plays_as_far_as_it_goes() {
    let cut = File { there: 0.5, ..STEADY };
    let path = folder_with("cut", &[("cut.wav", &cut)]);
    let mut robot = Robot::start(&["--folder", &path]);
    robot.wait(300);
    robot.load_chosen();
    let seen = robot.state();
    assert!((seen.number("/deck/read") - 10.0).abs() < 0.2, "{}", seen.at("/deck"));
    // Also when all of it was read before it came to the deck, which one start in two does here.
    assert!((seen.number("/deck/length") - 20.0).abs() < 0.2, "{}", seen.at("/deck"));
    // The waveform is dark from there on (W18), and after a moment the screen says why.
    // The thread that reads has real time, so it says that it came to the end when it wants to.
    until(&mut robot, |robot| robot.state().says("Only a part of this file can be read"));
    robot.all(&["tap play", "wait 9500"]);
    let deck = robot.deck();
    assert!(deck.plays() && (deck.place() - 9.5).abs() < 0.1, "{}", deck.at("/deck"));
    robot.wait(1500);
    let deck = robot.deck();
    assert!(!deck.plays() && (deck.place() - 10.0).abs() < 0.2, "it stops where the sound stops: {}", deck.at("/deck"));
}
