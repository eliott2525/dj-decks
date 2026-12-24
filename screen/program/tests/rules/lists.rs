//! The lists: L2 to L14.

use crate::files::{SHORT, folder, put, text, wav};
use crate::robot::{GREEN, ROWS, Robot, Seen, Word};
use serde_json::Value;

/// A name without capitals, accents and signs. The songs here have no other accents.
pub fn plain(name: &str) -> String {
    let small = name.to_lowercase().replace(['é', 'è', 'ê', 'É'], "e").replace(['ö', 'ó'], "o").replace(['ü'], "u");
    let letters: String = small.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    letters.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// L11: without `The` at the beginning.
pub fn sort_key(name: &str) -> String {
    let name = plain(name);
    name.strip_prefix("the ").map_or(name.clone(), str::to_owned)
}

/// The place of a key on the wheel: 1A, 1B, 2A ...
fn wheel(key: &str) -> (i64, bool) {
    const MINOR: [&str; 12] = ["Abm", "Ebm", "Bbm", "Fm", "Cm", "Gm", "Dm", "Am", "Em", "Bm", "Gbm", "Dbm"];
    const MAJOR: [&str; 12] = ["B", "Gb", "Db", "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E"];
    let key = key.replace("F#", "Gb").replace("C#", "Db").replace("G#", "Ab").replace("D#", "Eb").replace("A#", "Bb");
    let at = |names: [&str; 12]| names.iter().position(|n| *n == key).map(|i| i as i64 + 1);
    at(MINOR).map(|n| (n, false)).or_else(|| at(MAJOR).map(|n| (n, true))).unwrap_or_else(|| panic!("no key {key}"))
}

fn camelot(key: &str) -> String {
    let (number, major) = wheel(key);
    format!("{number}{}", if major { 'B' } else { 'A' })
}

fn goes_with(a: &str, b: &str) -> bool {
    let ((a, a_major), (b, b_major)) = (wheel(a), wheel(b));
    let steps = (a - b).rem_euclid(12).min((b - a).rem_euclid(12));
    if a_major == b_major { steps <= 1 } else { steps == 0 }
}

fn name<'a>(song: &'a Value, what: &str) -> &'a str {
    song[what].as_str().unwrap_or("")
}

fn in_order<T: PartialOrd + std::fmt::Debug>(songs: &[Value], down: bool, by: impl Fn(&Value) -> Option<T>) {
    let known: Vec<T> = songs.iter().map_while(&by).collect();
    assert!(songs[known.len()..].iter().all(|s| by(s).is_none()), "what nobody knows comes last");
    for two in known.windows(2) {
        assert!(if down { two[0] >= two[1] } else { two[0] <= two[1] }, "{two:?}, down: {down}");
    }
}

pub fn assert_by_bpm(songs: &[Value], down: bool) {
    in_order(songs, down, |s| s["bpm"].as_f64());
}

fn ids(songs: &[Value]) -> Vec<i64> {
    songs.iter().map(|s| s["id"].as_i64().expect("a number")).collect()
}

/// The songs were on the deck, one after the other, from the list of all tracks.
fn load_some(robot: &mut Robot, turns: &[i64]) -> Vec<i64> {
    let mut loaded = Vec::new();
    for turn in turns {
        robot.lists();
        robot.all(&[&format!("turn {turn} 5"), "wait 100"]);
        loaded.push(robot.state().song().expect("a song"));
        robot.load_chosen();
    }
    loaded
}

/// The word `Load` in the chosen row. With Info off, there is no big key at the right.
fn load_in_the_row(seen: &Seen) -> Option<Word> {
    seen.words().into_iter().find(|w| w.text.contains("Load"))
}

// L1.
#[test]
fn there_are_eight_lists_of_ten_rows() {
    let mut robot = Robot::songs(60);
    robot.lists();
    for kind in crate::robot::KINDS {
        assert!(robot.state().words().iter().any(|w| w.text == kind && w.x < 90.0), "{kind}");
    }
    assert_eq!(robot.state().first_column().len() as i64, ROWS);
}

// L2.
#[test]
fn a_slow_turn_goes_one_row_for_one_step() {
    let mut robot = Robot::songs(300);
    robot.lists();
    let mut at = 0;
    for (steps, rate) in [(1, 2), (5, 5), (12, 10), (-3, 10), (-1, 1), (20, 10)] {
        robot.all(&[&format!("turn {steps} {rate}"), "wait 300"]);
        at += steps;
        assert_eq!(robot.state().count("/list/chosen"), at, "turn {steps} {rate}");
    }
    robot.all(&["turn -100 10", "wait 100"]);
    assert_eq!(robot.state().count("/list/chosen"), 0);
    robot.all(&["turn 400 10", "wait 100"]);
    assert_eq!(robot.state().count("/list/chosen"), 299);
}

// L2, `reach` in the prototype: in 300 songs, 60 steps a second go 8 rows each.
#[test]
fn a_fast_turn_goes_further_and_shows_a_big_letter() {
    let mut robot = Robot::songs(300);
    robot.lists();
    let big = |robot: &mut Robot| robot.state().words().into_iter().find(|w| w.size > 80.0);
    robot.say("turn 20 60");
    let seen = robot.state();
    let far = seen.count("/list/chosen");
    // The first steps may count as slow ones, because nobody knows yet how fast they come.
    assert!((130..=160).contains(&far), "20 fast steps went {far} rows");
    let letter = sort_key(seen.text("/list/song/title")).to_uppercase().chars().next().expect("a letter").to_string();
    assert_eq!(big(&mut robot).map(|w| w.text), Some(letter));
    robot.wait(417);
    assert!(big(&mut robot).is_some(), "450 ms after the last step");
    robot.wait(67);
    assert!(big(&mut robot).is_none(), "it goes after 450 ms");
    robot.all(&["turn 3 5", "wait 20"]);
    assert!(big(&mut robot).is_none(), "a slow turn shows none");
}

// L2: in a short list every step is one row, however fast.
#[test]
fn a_fast_turn_in_a_short_list_misses_no_song() {
    let mut robot = Robot::songs(20);
    robot.lists();
    robot.all(&["turn 7 100", "wait 100"]);
    assert_eq!(robot.state().count("/list/chosen"), 7);
}

// L3.
#[test]
fn the_chosen_row_keeps_two_rows_around_it() {
    let mut robot = Robot::songs(60);
    robot.lists();
    let mut turns = vec![1; 62];
    turns.extend([-1; 62]);
    turns.extend([13, -4, 9, 25, -7, -7, 3, -30]);
    for turn in turns {
        robot.say(&format!("turn {turn} 5"));
        let seen = robot.state();
        let (at, top, many) = (seen.count("/list/chosen"), seen.count("/list/top"), seen.count("/list/many"));
        assert!((0..=many - ROWS).contains(&top));
        assert!(at - top >= 2 || top == 0, "row {} of the screen, song {at}", at - top);
        assert!(at - top <= ROWS - 3 || top == many - ROWS, "row {} of the screen, song {at}", at - top);
    }
}

// L5, L5a.
#[test]
fn each_list_remembers_its_place_its_order_and_its_direction() {
    let mut robot = Robot::songs(120);
    robot.lists();
    let mut old = Vec::new();
    let what = |seen: &Seen| {
        let rows: Vec<String> = seen
            .words()
            .into_iter()
            .filter(|w| w.x > 95.0 && w.x < 870.0 && w.y > 100.0 && w.y < 632.0)
            .map(|w| w.text)
            .collect();
        (seen.song(), seen.count("/list/top"), seen.text("/list/name").to_owned(), rows)
    };
    for (kind, column, touches, turn) in
        [("Track", "BPM", 2, 33), ("Added", "Artist", 1, 14), ("Playlist", "Key", 2, 3)]
    {
        robot.kind(kind);
        if kind == "Playlist" {
            robot.all(&["turn 1", "wait 400", "tap knob", "wait 400"]);
        }
        for _ in 0..touches {
            robot.head(column);
        }
        robot.all(&[&format!("turn {turn} 5"), "wait 500"]);
        old.push((kind, what(&robot.state())));
    }
    robot.kind("Artist");
    robot.all(&["turn 20 5", "wait 500"]);
    let artist = robot.state().chosen_name();
    robot.all(&["tap waveform", "wait 500", "tap browse", "wait 100"]);
    assert_eq!((robot.state().text("/list/kind"), robot.state().chosen_name()), ("Artist", artist));
    for (kind, before) in old {
        robot.kind(kind);
        if robot.state().yes("/list/naming") {
            robot.all(&["wait 400", "tap knob", "wait 100"]);
        }
        assert_eq!(what(&robot.state()), before, "{kind}");
    }
}

// L5a, L11.
#[test]
fn a_touch_on_a_head_sorts_and_a_second_one_turns_it_around() {
    let mut robot = Robot::songs(120);
    robot.lists();
    // The list of tracks begins sorted by title.
    let songs = robot.walk();
    assert_eq!(songs.len(), 120);
    let title = |s: &Value| Some(sort_key(name(s, "title")));
    in_order(&songs, false, title);
    assert!(
        songs.iter().any(|s| name(s, "title").starts_with("The "))
            && songs.iter().any(|s| name(s, "title").contains('é'))
    );
    let start =
        |robot: &mut Robot| assert_eq!((robot.state().count("/list/chosen"), robot.state().count("/list/top")), (0, 0));
    for down in [false, true] {
        robot.head("BPM");
        start(&mut robot);
        assert_by_bpm(&robot.walk(), down);
    }
    for down in [false, true] {
        robot.head("Key");
        start(&mut robot);
        in_order(&robot.walk(), down, |s| s["key"].as_str().map(wheel));
    }
    for down in [false, true] {
        robot.head("Artist");
        start(&mut robot);
        in_order(&robot.walk(), down, |s| Some(sort_key(name(s, "artist"))).filter(|a| !a.is_empty()));
    }
    for down in [false, true] {
        robot.head("Track");
        start(&mut robot);
        in_order(&robot.walk(), down, title);
    }
}

// L5a.
#[test]
fn a_playlist_opens_in_the_order_of_its_owner_and_a_third_touch_gives_it_back() {
    let mut robot = Robot::songs(120);
    robot.lists();
    robot.kind("Playlist");
    robot.all(&["turn 1", "wait 400", "tap knob", "wait 400"]);
    let old = ids(&robot.walk());
    assert!(old.len() > 5);
    for column in ["Track", "BPM"] {
        robot.head(column);
        let up = ids(&robot.walk());
        robot.head(column);
        let down = ids(&robot.walk());
        assert!(up != old && down != old && up != down, "{column}");
        robot.head(column);
        assert_eq!(robot.state().count("/list/chosen"), 0);
        assert_eq!(ids(&robot.walk()), old, "{column}");
    }
}

// L5a.
#[test]
fn the_history_has_the_newest_song_first_and_a_third_touch_gives_that_back() {
    let mut robot = Robot::songs(60);
    let mut loaded = load_some(&mut robot, &[0, 9, -4, 20]);
    loaded.reverse();
    robot.lists();
    robot.kind("History");
    assert_eq!(ids(&robot.walk()), loaded);
    robot.head("BPM");
    assert_by_bpm(&robot.walk(), false);
    robot.head("BPM");
    assert_by_bpm(&robot.walk(), true);
    robot.head("BPM");
    assert_eq!(ids(&robot.walk()), loaded);
}

// L5a, F3: folders are playlists, in the order of the file names.
#[test]
fn a_folder_inside_a_folder_is_a_playlist_in_the_order_of_its_files() {
    let dir = folder("playlists");
    let titled = |title: &'static str| crate::files::File {
        tags: match title {
            "Zoo" => &[("TIT2", "Zoo")],
            _ => &[("TIT2", "Ant")],
        },
        ..SHORT
    };
    put(&dir, "top.wav", &wav(&SHORT));
    put(&dir, "Friday/01.wav", &wav(&titled("Zoo")));
    put(&dir, "Friday/02.wav", &wav(&titled("Ant")));
    put(&dir, "Friday/10.wav", &wav(&SHORT));
    put(&dir, "Sunday/one.wav", &wav(&SHORT));
    let mut robot = Robot::start(&["--folder", &text(&dir)]);
    robot.wait(300);
    robot.lists();
    robot.kind("Playlist");
    let names: Vec<String> = robot.state().first_column().into_iter().map(|w| w.text).collect();
    assert_eq!(names, ["Friday", "Sunday"]);
    robot.all(&["wait 400", "tap knob", "wait 400"]);
    let titles: Vec<String> = robot.walk().iter().map(|s| name(s, "title").to_owned()).collect();
    assert_eq!(titles, ["Zoo", "Ant", "10"]);
}

// L6: 24 steps.
#[test]
fn a_finger_pulls_the_list_or_chooses_a_row() {
    let mut robot = Robot::songs(60);
    robot.lists();
    robot.all(&["turn 25 5", "wait 500"]);
    let (old, y) = (robot.state(), Robot::row(6));
    let row = |seen: &Seen| seen.count("/list/chosen") - seen.count("/list/top");
    // A finger that only shakes chooses the row, and only when it leaves.
    robot.say(&format!("touch down 400 {y}"));
    assert_eq!(robot.state().song(), old.song());
    robot.all(&[&format!("touch move 400 {}", y - 20.0), "wait 50"]);
    assert_eq!(robot.state().song(), old.song());
    robot.all(&[&format!("touch up 400 {}", y - 20.0), "wait 50"]);
    let seen = robot.state();
    assert_eq!((seen.count("/list/top"), row(&seen)), (old.count("/list/top"), 6));
    // A finger that moves further pulls, and chooses nothing when it leaves.
    let (top, song) = (seen.count("/list/top"), seen.song());
    robot.say(&format!("touch down 400 {}", Robot::row(4)));
    robot.all(&[
        &format!("touch move 400 {}", Robot::row(4) - 30.0),
        &format!("touch move 400 {}", Robot::row(2)),
        "wait 50",
    ]);
    assert_eq!(robot.state().count("/list/top"), top + 2, "the list follows the finger");
    robot.all(&[&format!("touch up 400 {}", Robot::row(2)), "wait 50"]);
    let seen = robot.state();
    assert_eq!((seen.count("/list/top"), seen.song()), (top + 2, song));
    // Pulled far: the chosen row stays in sight, because the knob loads it.
    robot.all(&["touch down 400 200", "touch move 400 300", "touch move 400 600", "touch up 400 600", "wait 50"]);
    let seen = robot.state();
    assert_eq!(seen.count("/list/top"), top + 2 - 8);
    assert!((0..ROWS).contains(&row(&seen)));
}

// L6: 350 ms.
#[test]
fn the_chosen_row_shows_load_and_a_double_tap_doesnt_load() {
    let mut robot = Robot::songs(60);
    robot.lists();
    // With Info on, the big key at the right takes its place, as in the prototype.
    robot.touch_text("Info");
    robot.finger(400.0, Robot::row(3));
    assert_eq!(robot.state().count("/list/chosen"), 3);
    assert!(load_in_the_row(&robot.state()).is_none());
    robot.finger(400.0, Robot::row(3));
    let load = load_in_the_row(&robot.state()).expect("Load in the row");
    // 110 ms went by since it came.
    robot.wait(120);
    robot.touch(&load);
    assert_eq!(robot.state().screen(), "browse", "too early");
    let song = robot.state().song();
    robot.wait(400);
    let load = load_in_the_row(&robot.state()).expect("Load is still in the row");
    robot.touch(&load);
    robot.wait(500);
    let seen = robot.state();
    assert_eq!((seen.screen(), seen.track()), ("wave", song));
}

// L6, Q1: while a track plays, the word in the row asks too, and nothing loads by itself.
#[test]
fn load_in_the_row_asks_while_a_track_plays() {
    let mut robot = Robot::playing(60);
    let old = robot.state().track();
    robot.lists();
    robot.touch_text("Info");
    robot.finger(400.0, Robot::row(5));
    robot.finger(400.0, Robot::row(5));
    robot.wait(500);
    let load = load_in_the_row(&robot.state()).expect("Load in the row");
    robot.touch(&load);
    robot.wait(300);
    let seen = robot.state();
    assert!(seen.track() == old && seen.plays());
    assert!(seen.asks(), "{:?}", seen.texts());
}

// L6.
#[test]
fn a_touch_on_the_chosen_name_opens_it() {
    let mut robot = Robot::songs(60);
    robot.lists();
    robot.kind("Artist");
    robot.finger(400.0, Robot::row(2));
    let seen = robot.state();
    assert!(seen.yes("/list/naming") && seen.count("/list/chosen") == 2);
    let artist = seen.chosen_name();
    robot.finger(400.0, Robot::row(2));
    let seen = robot.state();
    assert_eq!((seen.yes("/list/naming"), seen.text("/list/name")), (false, artist.as_str()));
    robot.say("tap back");
    let seen = robot.state();
    assert!(seen.yes("/list/naming") && seen.chosen_name() == artist);
}

// L7.
#[test]
fn keys_work_when_the_finger_comes_down() {
    let mut robot = Robot::songs(60);
    robot.lists();
    let (x, y) = robot.state().words().into_iter().find(|w| w.text == "Key" && w.x < 90.0).expect("Key").middle();
    robot.say(&format!("touch down {x} {y}"));
    assert_eq!(robot.state().text("/list/kind"), "Key");
    robot.say(&format!("touch up {x} {y}"));
    let (x, y) = robot.state().word("Info").middle();
    robot.kind("Track");
    assert!(robot.state().says("Genre"));
    robot.say(&format!("touch down {x} {y}"));
    assert!(!robot.state().says("Genre"));
}

// L8: 300 ms.
#[test]
fn a_push_opens_a_name_and_a_bounce_doesnt_load_from_it() {
    for (after, loads) in [(0, false), (150, false), (283, false), (317, true)] {
        let mut robot = Robot::songs(60);
        robot.lists();
        robot.kind("Playlist");
        robot.wait(400);
        robot.say("down knob");
        assert!(robot.state().yes("/list/naming"), "it counts when it comes up");
        robot.all(&["wait 60", "up knob"]);
        assert!(!robot.state().yes("/list/naming"));
        robot.wait(after);
        robot.all(&["down knob", "wait 20", "up knob", "wait 400"]);
        assert_eq!(robot.state().screen() == "wave", loads, "{after} ms after it opened");
    }
}

// L8, and the arrow at the top of the prototype: Back leaves a name, then the lists.
#[test]
fn back_leaves_the_name_first_and_then_the_lists() {
    let mut robot = Robot::songs(60);
    robot.lists();
    robot.kind("Playlist");
    robot.all(&["turn 1", "wait 400", "tap knob", "wait 400", "tap back"]);
    let seen = robot.state();
    assert!(seen.yes("/list/naming") && seen.count("/list/chosen") == 1 && seen.screen() == "browse");
    robot.say("tap back");
    assert_eq!(robot.state().screen(), "wave");
}

// L9, N8.
#[test]
fn the_right_side_shows_the_song_and_info_hides_it() {
    let mut robot = Robot::songs(60);
    robot.lists();
    let songs = robot.walk();
    let without =
        |what: &str| songs.iter().position(|s| s[what].is_null()).unwrap_or_else(|| panic!("all songs have a {what}"));
    for at in [0, without("bpm"), without("key")] {
        robot.say("turn -400 10");
        robot.all(&[&format!("turn {at} 5"), "wait 500"]);
        let seen = robot.state();
        let song = &songs[at];
        let bpm = song["bpm"].as_f64().map_or("–".to_owned(), |b| format!("{b:.1}"));
        let key = song["key"].as_str().map_or("–".to_owned(), camelot);
        for (x, y, right) in [(1080.0, 129.0, bpm), (1080.0, 233.0, key)] {
            assert_eq!(seen.word_at(x, y).map(|w| w.text), Some(right), "{song}");
        }
        for word in ["Length", "Genre", "Album", "Added"] {
            assert!(seen.says(word), "{word}");
        }
    }
    robot.touch_text("Info");
    assert!(!robot.state().says("Album"));
    robot.touch_text("Info");
    assert!(robot.state().says("Album"));
}

// L10.
#[test]
fn songs_that_were_on_the_deck_are_green() {
    let mut robot = Robot::songs(60);
    load_some(&mut robot, &[1, 2, 2]);
    robot.lists();
    robot.all(&["turn 2 5", "wait 100"]);
    let green: Vec<bool> = robot.state().first_column().iter().map(|w| w.colour == GREEN).collect();
    assert_eq!(green, [false, true, false, true, false, true, false, false, false, false]);
}

// L12: the tempo that plays, not the one that was recorded.
#[test]
fn the_lists_of_tempos_and_keys_begin_at_what_plays() {
    for tempo in [0.0, -4.0] {
        let mut robot = Robot::playing(300);
        robot.all(&[&format!("tempo {tempo}"), "wait 100"]);
        let song = robot.state().at("/deck/track").clone();
        robot.lists();
        robot.kind("BPM");
        let heard = song["bpm"].as_f64().expect("a tempo") * (1.0 + tempo / 100.0);
        assert_eq!(robot.state().chosen_name(), format!("{}", heard.floor()));
        robot.kind("Key");
        assert_eq!(robot.state().chosen_name(), camelot(name(&song, "key")));
    }
}

// L13.
#[test]
fn matching_has_the_keys_and_tempos_that_go_well_and_nothing_else() {
    let mut robot = Robot::songs(300);
    robot.lists();
    robot.kind("Matching");
    assert!(robot.state().says("Load a track with a BPM and a key first"));
    robot.kind("Track");
    let all = robot.walk();
    robot.say("turn -400 10");
    robot.load_chosen();
    for tempo in [0.0, 3.0] {
        robot.all(&[&format!("tempo {tempo}"), "wait 100"]);
        let on = robot.state().at("/deck/track").clone();
        let heard = on["bpm"].as_f64().expect("a tempo") * (1.0 + tempo / 100.0);
        robot.lists();
        robot.kind("Track");
        robot.kind("Matching");
        let got = ids(&robot.walk());
        let mut right = 0;
        for song in all.iter().filter(|s| s["id"] != on["id"]) {
            let (Some(bpm), Some(key)) = (song["bpm"].as_f64(), song["key"].as_str()) else {
                assert!(!got.contains(&song["id"].as_i64().expect("a number")), "{song}");
                continue;
            };
            let far = (heard / bpm - 1.0).abs();
            // The very edge depends on which of the two tempos is the whole.
            if (0.047..0.053).contains(&far) {
                continue;
            }
            let fits = far < 0.05 && goes_with(key, name(&on, "key"));
            right += i32::from(fits);
            assert_eq!(got.contains(&song["id"].as_i64().expect("a number")), fits, "{song} beside {on} at {heard:.2}");
        }
        assert!(right > 5, "only {right} songs go with it");
        robot.say("tap waveform");
    }
}

// L13: a track without a key or a tempo can't be matched.
#[test]
fn matching_asks_for_a_track_with_a_tempo_and_a_key() {
    for what in ["bpm", "key"] {
        let mut robot = Robot::songs(60);
        robot.lists();
        let at = robot.walk().iter().position(|s| s[what].is_null()).expect("a song without it");
        robot.all(&["turn -400 10", &format!("turn {at} 5"), "wait 500"]);
        robot.load_chosen();
        robot.lists();
        robot.kind("Matching");
        assert!(
            robot.state().says("Load a track with a BPM and a key first"),
            "without {what}: {:?}",
            robot.state().texts()
        );
    }
}

// L14.
#[test]
fn songs_without_a_fact_are_not_in_that_list() {
    let mut robot = Robot::songs(300);
    robot.lists();
    let all = robot.walk();
    for (kind, what) in [("BPM", "bpm"), ("Key", "key"), ("Artist", "artist")] {
        robot.kind(kind);
        let many = robot.state().count("/list/many");
        // The number behind each name says how many songs it has.
        let mut sum = 0;
        let mut last = String::new();
        robot.say("turn -999 10");
        for _ in 0..many {
            let seen = robot.state();
            let y = Robot::row(seen.count("/list/chosen") - seen.count("/list/top"));
            let count =
                seen.words().into_iter().filter(|w| w.x > 780.0 && w.x < 870.0 && (w.middle().1 - y).abs() < 12.0);
            sum += count.map(|w| w.text.parse::<usize>().expect("a number")).next().expect("how many");
            last = seen.chosen_name();
            robot.say("turn 1");
        }
        let known = all.iter().filter(|s| !s[what].is_null() && s[what] != "").count();
        assert!(known < all.len(), "all songs have a {what}");
        if kind == "Artist" {
            assert_eq!((sum, last.as_str()), (all.len(), "No artist"));
        } else {
            assert_eq!(sum, known, "{kind}");
        }
    }
}
