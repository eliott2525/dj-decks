//! The search: S1 to S6. A second, slow and simple search in this file says what must come out.

use crate::lists::{plain, sort_key};
use crate::robot::Robot;
use serde_json::Value;

struct Song {
    id: i64,
    title: String,
    title_words: Vec<String>,
    artist: String,
    all_words: Vec<String>,
}

fn words(text: &str) -> Vec<String> {
    plain(text).split_whitespace().map(str::to_owned).collect()
}

/// All songs, from the list of all tracks.
fn library(robot: &mut Robot) -> Vec<Song> {
    robot.lists();
    robot.kind("Track");
    robot.walk().iter().map(of).collect()
}

fn of(song: &Value) -> Song {
    let (title, artist) = (song["title"].as_str().expect("a title"), song["artist"].as_str().expect("an artist"));
    let title_words = words(title);
    let mut all_words = [title_words.clone(), words(artist)].concat();
    if let Some(bpm) = song["bpm"].as_f64() {
        all_words.push(format!("{}", bpm.floor()));
    }
    Song {
        id: song["id"].as_i64().expect("a number"),
        title: title.to_owned(),
        title_words,
        artist: artist.to_owned(),
        all_words,
    }
}

/// S1: does each asked word begin another word of these? It tries every way to pair them.
fn holds(asked: &[String], there: &[String]) -> bool {
    let Some((first, rest)) = asked.split_first() else { return true };
    (0..there.len())
        .any(|i| there[i].starts_with(first.as_str()) && holds(rest, &[&there[..i], &there[i + 1..]].concat()))
}

fn found<'a>(songs: &'a [Song], text: &str) -> Vec<&'a Song> {
    let asked = words(text);
    if asked.is_empty() {
        return Vec::new();
    }
    songs.iter().filter(|s| holds(&asked, &s.all_words)).collect()
}

/// S2.
fn rank(song: &Song, text: &str) -> u8 {
    let asked = words(text);
    if words(&song.title).join(" ").starts_with(&asked.join(" ")) {
        0
    } else if holds(&asked, &song.title_words) {
        1
    } else if words(&song.artist).join(" ").starts_with(&asked.join(" ")) {
        2
    } else {
        3
    }
}

fn clear(robot: &mut Robot) {
    while robot.state().screen() == "search" && !robot.state().text("/list/typed").is_empty() {
        robot.touch_text("Delete");
    }
}

// S1, S2.
#[test]
fn a_search_finds_the_right_songs_in_the_right_order() {
    let mut robot = Robot::songs(300);
    let songs = library(&mut robot);
    // Made of words that the songs really have. "the" is left out: whether it counts at the beginning isn't said.
    let texts = [
        "128",
        "119",
        "am",
        "blue",
        "band blue",
        "cafe",
        "cafe b",
        "bl 12",
        "12 band la",
        "o o",
        "a a a",
        "night lost",
        "h",
        "lo lo",
    ];
    let mut tried = 0;
    for text in texts {
        let right = found(&songs, text);
        // Only what the lit keys allow can be typed.
        if right.is_empty() {
            continue;
        }
        tried += 1;
        robot.search(text);
        let seen = robot.state();
        assert_eq!(seen.text("/list/typed"), text);
        assert_eq!(seen.count("/list/many") as usize, right.len(), "songs for '{text}'");
        assert_eq!(seen.count("/list/chosen"), 0);
        let got: Vec<i64> = robot.walk().iter().map(|s| s["id"].as_i64().expect("a number")).collect();
        let got: Vec<&Song> = got.iter().map(|id| songs.iter().find(|s| s.id == *id).expect("a song")).collect();
        for song in &right {
            assert!(got.iter().any(|g| g.id == song.id), "'{text}' doesn't find {}", song.title);
        }
        for two in got.windows(2) {
            let order = |s: &Song| (rank(s, text), sort_key(&s.title));
            assert!(
                order(two[0]) <= order(two[1]),
                "'{text}': {} by {} before {} by {}",
                two[0].title,
                two[0].artist,
                two[1].title,
                two[1].artist
            );
        }
        clear(&mut robot);
    }
    assert!(tried >= 10, "only {tried} texts had songs");
}

// S1: `128` finds 128.0 and 128.5.
#[test]
fn a_whole_number_finds_every_tempo_that_begins_with_it() {
    let mut robot = Robot::songs(300);
    let songs = library(&mut robot).len();
    assert_eq!(songs, 300);
    robot.search("128");
    let found = robot.walk();
    let parts: std::collections::BTreeSet<i64> =
        found.iter().map(|s| (s["bpm"].as_f64().expect("a tempo") * 10.0).round() as i64).collect();
    assert!(parts.iter().all(|bpm| (1280..1290).contains(bpm)), "{parts:?}");
    assert!(parts.len() > 2, "{parts:?}");
}

// S3.
#[test]
fn only_letters_that_lead_to_a_song_are_lit() {
    let mut robot = Robot::songs(120);
    let songs = library(&mut robot);
    robot.search("");
    for text in ["", "b", "bl", "blue", "blue ", "blue b", "1", "12", "128", "128 ", "l l", "cafe"] {
        if !text.is_empty() && found(&songs, text).is_empty() {
            continue;
        }
        clear(&mut robot);
        robot.search(text);
        for c in ('a'..='z').chain('0'..='9') {
            let leads = !found(&songs, &format!("{text}{c}")).is_empty();
            assert_eq!(!robot.key(c).is_faint(), leads, "'{c}' after '{text}'");
        }
        let another = ('a'..='z').chain('0'..='9').any(|c| !found(&songs, &format!("{text} {c}")).is_empty());
        let can_end = !text.is_empty() && !text.ends_with(' ');
        let lit = !robot.key(' ').is_faint();
        assert!(!lit || can_end && another, "Space is lit after '{text}'");
        // With one song left, another word leads nowhere new, and the prototype leaves Space faint.
        assert!(lit || !can_end || !another || found(&songs, text).len() == 1, "Space is faint after '{text}'");
        assert_eq!(robot.state().word("Delete").is_faint(), text.is_empty());
    }
}

// S3.
#[test]
fn a_faint_key_does_nothing() {
    let mut robot = Robot::songs(120);
    robot.search("bl");
    let old = robot.state();
    let mut faint = 0;
    for c in ('a'..='z').chain('0'..='9') {
        if robot.key(c).is_faint() {
            faint += 1;
            robot.type_one(c);
            let seen = robot.state();
            assert_eq!(
                (seen.at("/list/typed"), seen.at("/list/many")),
                (old.at("/list/typed"), old.at("/list/many")),
                "{c}"
            );
        }
    }
    assert!(faint > 20);
}

// S5: half a second, then 9 times a second.
#[test]
fn delete_takes_one_letter_and_goes_on_when_it_is_held() {
    let mut robot = Robot::songs(120);
    // The longest title gives enough to delete.
    robot.lists();
    let title = robot.walk().iter().map(|s| plain(s["title"].as_str().expect("a title"))).max_by_key(String::len);
    let title: String = title.expect("a song").chars().take(24).collect();
    let text = title.trim();
    robot.search(text);
    let letters = |robot: &mut Robot| robot.state().text("/list/typed").chars().count();
    let all = letters(&mut robot);
    assert!(all >= 20, "'{text}' became {all} letters");
    let (x, y) = robot.state().word("Delete").middle();
    robot.say(&format!("touch down {x} {y}"));
    assert_eq!(letters(&mut robot), all - 1, "it counts when the finger comes down");
    robot.wait(467);
    assert_eq!(letters(&mut robot), all - 1);
    robot.wait(66);
    assert_eq!(letters(&mut robot), all - 2);
    robot.wait(1000);
    let gone = all - 2 - letters(&mut robot);
    assert!((8..=10).contains(&gone), "{gone} letters in a second");
    robot.say(&format!("touch up {x} {y}"));
    let left = letters(&mut robot);
    robot.wait(1000);
    assert_eq!(letters(&mut robot), left, "it stops when the finger leaves");
}

// S6.
#[test]
fn the_text_stays_after_a_look_at_the_waveform_and_goes_after_a_load() {
    let mut robot = Robot::loaded(120);
    robot.search("bl");
    robot.all(&["turn 2", "wait 100"]);
    let old = robot.state();
    robot.all(&["tap waveform", "wait 300", "tap search", "wait 100"]);
    let seen = robot.state();
    assert_eq!((seen.text("/list/typed"), seen.song(), seen.at("/list/top")), ("bl", old.song(), old.at("/list/top")));
    robot.all(&["tap browse", "wait 300", "tap search", "wait 400"]);
    assert_eq!(robot.state().text("/list/typed"), "bl");
    robot.all(&["tap knob", "wait 500"]);
    let seen = robot.state();
    assert_eq!((seen.screen(), seen.track()), ("wave", old.song()));
    robot.all(&["tap search", "wait 100"]);
    let seen = robot.state();
    assert_eq!((seen.text("/list/typed"), seen.count("/list/many")), ("", 0));
    assert!(seen.says("Title, artist or BPM"));
}

// S6: a load from the lists counts too.
#[test]
fn a_load_from_a_list_empties_the_search_too() {
    let mut robot = Robot::songs(60);
    robot.search("b");
    robot.load_chosen();
    robot.all(&["tap search", "wait 100"]);
    assert_eq!(robot.state().text("/list/typed"), "");
}

// L5a, S2: a third touch on the head gives back the order of the search.
#[test]
fn a_search_can_be_sorted_and_put_back() {
    let mut robot = Robot::songs(300);
    robot.search("b");
    let ids = |robot: &mut Robot| robot.walk().iter().map(|s| s["id"].as_i64()).collect::<Vec<_>>();
    let old = ids(&mut robot);
    robot.head("BPM");
    assert_eq!(robot.state().count("/list/chosen"), 0);
    let up = robot.walk();
    crate::lists::assert_by_bpm(&up, false);
    robot.head("BPM");
    let down = robot.walk();
    crate::lists::assert_by_bpm(&down, true);
    robot.head("BPM");
    assert_eq!(ids(&mut robot), old);
}
