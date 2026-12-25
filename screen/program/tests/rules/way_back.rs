//! The test of chapter 4: search during a track, and get back to the waveform in one move, while the music goes on.

use crate::robot::{KINDS, Music, Robot};

/// The ways back that take one press or one touch: the button Waveform, the button Browse once more, and a touch on the
/// line at the bottom (L1).
const WAYS: [&[&str]; 3] =
    [&["down waveform", "up waveform"], &["down browse", "up browse"], &["touch down 640 680", "touch up 640 680"]];

/// Goes back with one move. It counts at the press already, and the music never notices.
fn one_move_goes_back(robot: &mut Robot, music: &mut Music, way: &[&str]) {
    assert_ne!(robot.state().screen(), "wave", "{}", robot.story());
    music.goes_on(robot);
    robot.say(way[0]);
    assert_eq!(robot.state().screen(), "wave", "{} doesn't go back\n{}", way[0], robot.story());
    music.during(robot, &["wait 17", "wait 43", way[1], "wait 17", "wait 500"]);
    let seen = robot.state();
    assert_eq!(seen.screen(), "wave", "{}", robot.story());
    assert!(!seen.asks());
}

// Chapter 4, L1.
#[test]
fn from_each_of_the_eight_lists_one_move_goes_back_and_the_music_plays_on() {
    let mut robot = Robot::playing(60);
    let mut music = Music::listen(&mut robot);
    for kind in KINDS {
        for way in WAYS {
            music.during(&mut robot, &["tap browse", "wait 300"]);
            robot.kind(kind);
            music.during(&mut robot, &["turn 3", "wait 100"]);
            one_move_goes_back(&mut robot, &mut music, way);
        }
    }
}

// Chapter 4, L8: inside an artist, a tempo, a key and a playlist.
#[test]
fn from_inside_a_name_one_move_goes_back_and_the_music_plays_on() {
    let mut robot = Robot::playing(60);
    let mut music = Music::listen(&mut robot);
    for kind in ["Artist", "BPM", "Key", "Playlist"] {
        for way in WAYS {
            music.during(&mut robot, &["tap browse", "wait 300"]);
            robot.kind(kind);
            // The second time, the list may be open inside the name already.
            if robot.state().yes("/list/naming") {
                music.during(&mut robot, &["wait 300", "tap knob", "wait 300"]);
            }
            let seen = robot.state();
            assert!(!seen.yes("/list/naming") && !seen.text("/list/name").is_empty(), "{kind}: {}", seen.at("/list"));
            one_move_goes_back(&mut robot, &mut music, way);
        }
    }
}

// Chapter 4: with letters typed. The button Search is the way in and out here, as Browse is for the lists.
#[test]
fn from_a_search_with_letters_typed_one_move_goes_back_and_the_music_plays_on() {
    let mut robot = Robot::playing(60);
    let mut music = Music::listen(&mut robot);
    for way in [WAYS[0], &["down search", "up search"], WAYS[2]] {
        music.during(&mut robot, &["tap search", "wait 300"]);
        while !robot.state().text("/list/typed").is_empty() {
            robot.touch_text("Delete");
        }
        robot.search("am");
        let seen = robot.state();
        assert_eq!((seen.screen(), seen.text("/list/typed")), ("search", "am"));
        assert!(seen.count("/list/many") > 0);
        music.during(&mut robot, &["turn 1", "wait 100"]);
        one_move_goes_back(&mut robot, &mut music, way);
    }
}

// Chapter 4, Q5.
#[test]
fn from_the_question_the_waveform_button_goes_back_and_loads_nothing() {
    let mut robot = Robot::playing(60);
    let mut music = Music::listen(&mut robot);
    music.during(&mut robot, &["tap browse", "wait 400", "turn 3", "wait 200"]);
    robot.make_it_ask();
    one_move_goes_back(&mut robot, &mut music, WAYS[0]);
    // Also in a search.
    music.during(&mut robot, &["tap search", "wait 400"]);
    robot.search("b");
    robot.wait(300);
    robot.make_it_ask();
    one_move_goes_back(&mut robot, &mut music, WAYS[0]);
    // The question doesn't wait in the lists.
    music.during(&mut robot, &["tap browse", "wait 100"]);
    assert!(!robot.state().asks());
}

// L1, S6: a DJ looks around for a long time, with everything that lists have.
#[test]
fn the_music_plays_on_while_someone_looks_through_everything() {
    let mut robot = Robot::playing(300);
    let mut music = Music::listen(&mut robot);
    music.during(&mut robot, &["tap browse", "wait 100"]);
    for kind in KINDS {
        robot.kind(kind);
        for column in ["BPM", "Artist"] {
            if !robot.state().yes("/list/naming") {
                robot.head(column);
            }
        }
        music
            .during(&mut robot, &["turn 40 60", "wait 100", "turn -20 60", "touch down 400 500", "touch move 400 200"]);
        music.during(&mut robot, &["touch up 400 200", "wait 50", "tap back", "tap back", "tap browse", "wait 50"]);
        if robot.state().screen() == "wave" {
            music.during(&mut robot, &["tap browse", "wait 50"]);
        }
    }
    robot.search("a");
    music.goes_on(&mut robot);
}
