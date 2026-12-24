//! Loading while a track plays: Q1 to Q6.

use crate::files::{STEADY, folder_with};
use crate::robot::{Music, ORANGE, Robot};

const ASKS: &str = "Player 1 is playing. Replace the track?";

/// The lists are open, the fourth song is chosen, and the first one plays.
fn ready() -> (Robot, Music) {
    let mut robot = Robot::playing(40);
    robot.lists();
    robot.all(&["turn 3", "wait 500"]);
    let music = Music::listen(&mut robot);
    (robot, music)
}

/// The colour of the key at the right, from a picture: the words on it stay dark.
fn colour_of_the_key(robot: &mut Robot, name: &str) -> (u8, u8, u8) {
    let word = robot.state().find("Hold to load").or_else(|| robot.state().find("Load")).expect("the key at the right");
    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("rules-{name}.png"));
    robot.say(&format!("picture {}", file.display()));
    let bytes = std::io::BufReader::new(std::fs::File::open(&file).expect("a picture"));
    let mut reader = png::Decoder::new(bytes).read_info().expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut pixels).expect("its pixels");
    assert_eq!((info.width, info.height), (1280, 720));
    let each = info.color_type.samples();
    let at = ((word.y as usize + 4) * 1280 + word.x as usize - 12) * each;
    (pixels[at], pixels[at + 1], pixels[at + 2])
}

// Q1.
#[test]
fn a_paused_deck_loads_at_once() {
    let mut robot = Robot::playing(40);
    robot.all(&["tap play", "wait 100"]);
    robot.lists();
    robot.all(&["turn 2", "wait 100"]);
    let song = robot.state().song();
    assert!(robot.state().says("Load") && !robot.state().says("Hold to load"));
    robot.all(&["down knob", "wait 60", "up knob"]);
    let seen = robot.state();
    assert!(!seen.asks());
    assert_eq!(seen.screen(), "wave");
    robot.wait(300);
    assert_eq!(robot.state().track(), song);
}

// Q2: 350 ms.
#[test]
fn a_short_push_loads_nothing_and_a_hold_asks() {
    let (mut robot, mut music) = ready();
    assert!(robot.state().says("Hold to load"));
    for (ms, asks) in [(60, false), (200, false), (317, false), (383, true)] {
        music.during(&mut robot, &["down knob", &format!("wait {ms}")]);
        assert_eq!(robot.state().asks(), asks, "held for {ms} ms");
        music.during(&mut robot, &["up knob", "wait 500"]);
        assert_eq!(robot.state().asks(), asks, "held for {ms} ms and let go");
        assert_eq!(robot.state().screen(), "browse");
    }
}

// Q2: the key at the right does the same.
#[test]
fn the_key_at_the_right_must_be_held_too() {
    let (mut robot, mut music) = ready();
    let (x, y) = robot.state().word("Hold to load").middle();
    let (down, up) = (format!("touch down {x} {y}"), format!("touch up {x} {y}"));
    music.during(&mut robot, &[&down, "wait 317", &up, "wait 500"]);
    assert!(!robot.state().asks());
    music.during(&mut robot, &[&down, "wait 383"]);
    assert!(robot.state().asks());
    music.during(&mut robot, &[&up, "wait 500"]);
    assert!(robot.state().asks(), "the end of the hold is no answer");
}

// Q2: orange for 1.2 seconds.
#[test]
fn after_a_short_push_the_key_at_the_right_is_orange_for_a_moment() {
    let (mut robot, _) = ready();
    let orange = u32::from_str_radix(&ORANGE[1..], 16).expect("a colour").to_be_bytes();
    let near = |(r, g, b): (u8, u8, u8)| {
        [(r, orange[1]), (g, orange[2]), (b, orange[3])].iter().all(|(a, b)| a.abs_diff(*b) < 24)
    };
    assert!(!near(colour_of_the_key(&mut robot, "before")));
    robot.all(&["down knob", "wait 100", "up knob", "wait 100"]);
    let colour = colour_of_the_key(&mut robot, "orange");
    assert!(near(colour), "{colour:?}");
    robot.wait(1000);
    assert!(near(colour_of_the_key(&mut robot, "still")));
    robot.wait(200);
    assert!(!near(colour_of_the_key(&mut robot, "after")));
}

// Q3.
#[test]
fn the_question_names_the_player_and_the_new_track() {
    let (mut robot, _) = ready();
    let title = robot.state().text("/list/song/title").to_owned();
    robot.make_it_ask();
    let seen = robot.state();
    for word in [ASKS, "Cancel", "Load"] {
        assert!(seen.says(word), "{word}: {:?}", seen.texts());
    }
    let start: String = title.chars().take(20).collect();
    assert!(seen.words().iter().any(|w| w.text.starts_with(&start) && w.y > 280.0 && w.y < 400.0 && w.x > 300.0));
    assert!(seen.yes("/question/load"), "Load is chosen");
}

// Q3, D4.
#[test]
fn the_knob_chooses_between_cancel_and_load_and_a_push_takes_it() {
    let (mut robot, mut music) = ready();
    robot.make_it_ask();
    for (turn, load) in [("turn -1", false), ("turn 1", true), ("turn 1", true), ("turn -1", false)] {
        robot.all(&[turn, "wait 30"]);
        assert_eq!(robot.state().yes("/question/load"), load, "after {turn}");
    }
    music.during(&mut robot, &["tap knob", "wait 500"]);
    let seen = robot.state();
    assert!(!seen.asks());
    assert_eq!(seen.screen(), "browse", "Cancel stays in the list");
    let song = seen.song();
    robot.make_it_ask();
    robot.all(&["tap knob", "wait 500"]);
    let seen = robot.state();
    assert_eq!((seen.screen(), seen.track(), seen.text("/deck/state")), ("wave", song, "paused"));
    assert_eq!(seen.place(), 0.0);
}

// Q3 by touch.
#[test]
fn the_keys_of_the_question_answer_a_finger() {
    let (mut robot, mut music) = ready();
    let song = robot.state().song();
    robot.make_it_ask();
    robot.touch_text("Cancel");
    assert!(!robot.state().asks());
    music.goes_on(&mut robot);
    robot.make_it_ask();
    robot.touch_text("Load");
    robot.wait(500);
    assert_eq!(robot.state().track(), song);
}

// Q4: 300 ms.
#[test]
fn nothing_answers_the_question_in_its_first_moment() {
    for answer in ["down knob", "touch down 794 440", "touch down 486 440"] {
        let (mut robot, mut music) = ready();
        // The hold is over 350 ms after the press, and then the question comes.
        robot.say("down knob");
        while !robot.state().asks() {
            music.during(&mut robot, &["wait 10"]);
        }
        let up = answer.replace("down", "up");
        music.during(&mut robot, &["up knob", "wait 100", answer, "wait 10", &up, "wait 150", answer, "wait 10", &up]);
        assert!(robot.state().asks(), "{answer} after 260 ms");
        robot.all(&["wait 80", answer, "wait 10", &up, "wait 50"]);
        assert!(!robot.state().asks(), "{answer} after 360 ms");
    }
}

// Q5.
#[test]
fn every_way_out_cancels_the_question() {
    let ways: [(&[&str], Option<&str>); 7] = [
        (&["down back", "up back"], None),
        (&["down browse", "up browse"], None),
        (&["down search", "up search"], None),
        (&["down waveform", "up waveform"], Some("wave")),
        (&["touch down 150 300", "touch up 150 300"], Some("browse")),
        (&["touch down 1200 60", "touch up 1200 60"], Some("browse")),
        (&["touch down 640 680", "touch up 640 680"], None),
    ];
    for (way, screen) in ways {
        let (mut robot, mut music) = ready();
        robot.make_it_ask();
        music.during(&mut robot, way);
        music.during(&mut robot, &["wait 500"]);
        let seen = robot.state();
        assert!(!seen.asks() && !seen.says(ASKS), "{way:?}");
        if let Some(screen) = screen {
            assert_eq!(seen.screen(), screen, "{way:?}");
        }
        assert!(seen.at("/coming").is_null());
    }
}

// Q5: nothing is left to protect.
#[test]
fn the_question_closes_when_the_track_stops() {
    let (mut robot, _) = ready();
    robot.make_it_ask();
    let old = robot.deck().track();
    robot.all(&["tap play", "wait 100"]);
    let seen = robot.state();
    assert!(!seen.asks() && !seen.plays());
    assert_eq!((seen.track(), seen.screen()), (old, "browse"), "and it loads nothing");
}

// Q5: also at the end of the track.
#[test]
fn the_question_closes_when_the_track_ends() {
    let mut robot = Robot::loaded(40);
    let length = robot.deck().number("/deck/length");
    for (beats, left) in [(32, 25.0), (4, 6.0)] {
        while length - robot.deck().place() > left {
            robot.all(&[&format!("jump {beats}"), "wait 100"]);
        }
    }
    robot.all(&["tap play", "tap browse", "wait 400", "turn 2", "wait 300"]);
    robot.make_it_ask();
    while robot.deck().plays() {
        assert!(robot.state().asks());
        robot.wait(200);
    }
    robot.wait(50);
    assert!(!robot.state().asks());
}

// Q6.
#[test]
fn the_question_goes_away_with_its_song() {
    let (mut robot, mut music) = ready();
    robot.make_it_ask();
    music.during(&mut robot, &["pull", "wait 200"]);
    assert!(!robot.state().asks(), "pulled out");

    let two = [("one.wav", &STEADY), ("two.wav", &STEADY)];
    let mut robot = Robot::start(&["--folder", &folder_with("question_from", &two)]);
    robot.wait(300);
    robot.load_chosen();
    robot.say("tap play");
    robot.lists();
    robot.make_it_ask();
    let place = robot.deck().place();
    robot.all(&[&format!("folder {}", folder_with("question_to", &two)), "wait 300"]);
    let seen = robot.state();
    assert!(!seen.asks(), "another source");
    assert!(seen.plays() && seen.place() > place, "and the music plays on");
}

// Q2, L8: a hold that began on another screen, or that became a turn, is no hold on a song.
#[test]
fn a_hold_counts_only_when_it_stays_a_hold() {
    let (mut robot, mut music) = ready();
    music.during(&mut robot, &["down knob", "wait 200", "turn 1", "wait 600", "up knob", "wait 300"]);
    assert!(!robot.state().asks(), "the knob was turned");
    music.during(&mut robot, &["down knob", "wait 100", "tap waveform", "wait 1000", "up knob", "wait 100"]);
    let seen = robot.state();
    assert_eq!((seen.screen(), seen.asks(), seen.text("/open")), ("wave", false, "nothing"));
    music.during(&mut robot, &["down knob", "wait 50", "tap browse", "wait 600", "up knob", "wait 300"]);
    assert!(!robot.state().asks(), "it began on the waveform");
}
