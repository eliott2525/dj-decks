//! Sticks that are made here, without the program of the Mac: damaged ones, odd beats, odd names, and songs that aren't
//! what the library says. `library/cli/tests/player.rs` has the way from a folder of music to the sound.

mod tools;

use deck_bench::tracks::{kicks, places};
use decks_store::{Ready, corrections, publish};
use decks_types::{AudioId, Correction, Damage, Device, Field, Grid, Library, Song, Stamp, What};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use tools::*;

/// Of each song here: half a second.
const FRAMES: usize = 24_000;

struct Stick {
    folder: Folder,
    ready: Ready,
    library: Library,
}

fn grid(bpm: f64, first: f64) -> Grid {
    Grid { bpm, first, bar: true }
}

fn sum(file: &[u8]) -> [u8; 16] {
    *blake3::hash(file).as_bytes().first_chunk().unwrap()
}

impl Stick {
    /// A published stick. Each song has the start of its number, its title, and what a program found.
    fn new(songs: &[(&str, &str, Option<Grid>)]) -> Stick {
        let folder = Folder::new();
        fs::create_dir_all(folder.path("stick/DECKS/MUSIC")).unwrap();
        let ready = Ready::test_folder(folder.path("stick").as_ref()).unwrap();
        let mut stick = Stick { folder, ready, library: Library { stick: 7, decoder: 1, ..Library::default() } };
        for (at, (number, title, found)) in songs.iter().enumerate() {
            let file = wav(RATE, 2, places(at as u64 * 1_000_000, FRAMES).as_flattened());
            let place = format!("DECKS/MUSIC/{at}.wav");
            fs::write(stick.path(&place), &file).unwrap();
            stick.library.songs.push(Song {
                id: AudioId::parse(&format!("{number:0<32}")).unwrap(),
                place,
                size: file.len() as u64,
                sum: sum(&file),
                title: title.to_string(),
                artist: String::new(),
                album: String::new(),
                genre: String::new(),
                seconds: 0.5,
                found_grid: *found,
                beats_doubt: false,
                bar_doubt: false,
                found_key: None,
                key_doubt: false,
                damage: Damage::default(),
                added: 0,
            });
        }
        stick.publish();
        stick
    }

    /// Another sound for a song, and a library that knows it.
    fn sound(&mut self, song: usize, frames: &[[f32; 2]]) {
        let file = wav(RATE, 2, frames.as_flattened());
        let song = &mut self.library.songs[song];
        (song.size, song.sum) = (file.len() as u64, sum(&file));
        fs::write(self.folder.path(&format!("stick/{}", song.place)), file).unwrap();
        self.publish();
    }

    /// With one song, called "Night", that has 120 beats per minute from 0.1 s on.
    fn night() -> Stick {
        Stick::new(&[("ab12", "Night", Some(grid(120.0, 0.1)))])
    }

    fn publish(&mut self) {
        self.library.number += 1;
        publish(&self.ready, &self.library).unwrap();
    }

    fn path(&self, place: &str) -> String {
        self.folder.path(&format!("stick/{place}"))
    }

    fn correction(&self, by: u32, count: u64, what: What, decoder: u32) -> Correction {
        let stamp = Stamp { count, by: Device(by) };
        Correction { id: self.library.songs[0].id, what, stamp, replaces: Vec::new(), decoder }
    }

    /// A player says something about the first song.
    fn say(&self, by: u32, count: u64, what: What, decoder: u32) {
        corrections::add(&self.ready, &self.correction(by, count, what, decoder)).unwrap();
    }

    fn everything(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let (mut all, mut open) = (Vec::new(), vec![PathBuf::from(self.path(""))]);
        while let Some(folder) = open.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() { open.push(path) } else { all.push((path.clone(), fs::read(path).unwrap())) }
            }
        }
        all.sort();
        all
    }

    /// Runs deck-play in this folder. Whatever it does, the stick stays as it is.
    fn deck_in(&self, current: &str, args: &[&str]) -> Done {
        let before = self.everything();
        let mut command = Command::new(env!("CARGO_BIN_EXE_deck-play"));
        command.args(args).current_dir(self.folder.path(current));
        let done = finish(&mut command, Input::Closed, Duration::from_secs(30)).expect("it hangs");
        assert!(done.code.is_some() && !done.all().contains("panicked"), "{args:?}: {}", done.all());
        assert!(self.everything() == before, "{args:?} changed the stick");
        done
    }

    /// The options of a short run, and then these.
    fn options<'a>(&self, more: &[&'a str]) -> Vec<&'a str> {
        fs::write(self.folder.path("short.txt"), "0.05 play\n0.1 loop 1/8\n0.2 end\n").unwrap();
        [&["run", "--runs", "1", "--script", "short.txt", "--stick", "stick"], more].concat()
    }

    /// Plays a song, given by words and options, and gives its report.
    #[track_caller]
    fn play(&self, words: &[&str]) -> (String, Value) {
        let args = [&["--json", "report.json"], words].concat();
        let done = self.deck_in("", &self.options(&args));
        assert!(matches!(done.code, Some(0 | 1)), "{words:?}: {}", done.all());
        let report = fs::read_to_string(self.folder.path("report.json")).unwrap();
        (done.all(), serde_json::from_str(&report).unwrap())
    }

    /// Doesn't play, and gives the message.
    #[track_caller]
    fn refuses(&self, words: &[&str]) -> String {
        let done = self.deck_in("", &self.options(words));
        assert!(done.code == Some(2) && !done.err.trim().is_empty(), "{words:?}: {:?} {}", done.code, done.all());
        done.err
    }

    fn doubts(&self) -> Value {
        self.play(&["night"]).1["track"]["grid"]["doubts"].clone()
    }
}

/// Makes a file of the library, or of corrections, say that a newer version wrote it. Both have the same kind of start.
fn make_newer(path: &str) {
    let mut file = fs::read(path).unwrap();
    file[8] += 1;
    let sum = blake3::hash(&file[..60]);
    file[60..68].copy_from_slice(&sum.as_bytes()[..8]);
    fs::write(path, file).unwrap();
}

/// Changes the last byte.
fn damage(path: &str) {
    let mut file = fs::read(path).unwrap();
    *file.last_mut().unwrap() ^= 1;
    fs::write(path, file).unwrap();
}

#[test]
fn a_damaged_library_is_told_and_all_three_damaged_are_refused() {
    let mut stick = Stick::night();
    stick.library.songs[0].found_grid = Some(grid(130.0, 0.2));
    stick.publish();
    assert_eq!(stick.play(&["night"]).1["track"]["grid"]["bpm"], 130.0);
    damage(&stick.path("DECKS/LIBRARY.2"));
    let (text, report) = stick.play(&["night"]);
    assert_eq!((&report["track"]["grid"]["bpm"], &report["stick"]["older"]), (&json!(120.0), &json!(true)));
    assert!(text.contains("newest library on the stick is damaged"), "{text}");
    let find = stick.deck_in("", &["find", "stick"]);
    assert!(find.code == Some(0) && find.out.contains("damaged") && find.out.contains("120.00"), "{}", find.all());
    damage(&stick.path("DECKS/LIBRARY.1"));
    assert!(stick.refuses(&["night"]).contains("No complete copy of the library"));
    assert_eq!(stick.deck_in("", &["find", "stick"]).code, Some(2));
}

#[test]
fn files_of_a_newer_version_are_refused() {
    let stick = Stick::night();
    stick.say(5, 1, What::Grid(Some(grid(125.0, 0.3))), 1);
    make_newer(&stick.path("DECKS/00000005.C2"));
    assert!(stick.refuses(&["night"]).contains("newer version"));
    let stick = Stick::night();
    make_newer(&stick.path("DECKS/LIBRARY.1"));
    assert!(stick.refuses(&["night"]).contains("newer version"));
}

#[test]
fn a_correction_that_cant_be_read_any_more_is_counted_and_told() {
    let stick = Stick::night();
    stick.say(5, 1, What::Grid(Some(grid(125.0, 0.3))), 1);
    // It is in C1 and C2, and C3 says that nothing was there before. One of the two is enough.
    damage(&stick.path("DECKS/00000005.C2"));
    let (_, report) = stick.play(&["night"]);
    assert_eq!((&report["track"]["grid"]["from"], &report["stick"]["lost_corrections"]), (&json!("owner"), &json!(0)));
    damage(&stick.path("DECKS/00000005.C1"));
    let (text, report) = stick.play(&["night"]);
    let from = &report["track"]["grid"]["from"];
    assert_eq!((from, &report["stick"]["lost_corrections"]), (&json!("program"), &json!(1)));
    assert!(text.contains("1 correction of a player on this stick can't be read any more."), "{text}");
}

#[test]
fn only_beats_of_another_decoder_have_that_doubt() {
    let owner = What::Grid(Some(grid(125.0, 0.3)));
    let found = What::Found(Field::Grid);
    for (library, said, wanted) in [
        (1, None, json!([])),
        (2, None, json!(["decoder"])),
        (1, Some((owner, 1)), json!([])),
        (2, Some((owner, 1)), json!([])),
        (1, Some((owner, 2)), json!(["decoder"])),
        (2, Some((owner, 2)), json!(["decoder"])),
        // The owner took the word back, so it doesn't matter who heard it.
        (1, Some((found, 2)), json!([])),
        (2, Some((found, 1)), json!(["decoder"])),
    ] {
        let mut stick = Stick::night();
        stick.library.decoder = library;
        stick.publish();
        if let Some((what, decoder)) = said {
            stick.say(5, 1, what, decoder);
        }
        assert_eq!(stick.doubts(), wanted, "the library has decoder {library}, and the owner said {said:?}");
    }
}

#[test]
fn two_devices_that_disagree_are_told() {
    let mut stick = Stick::night();
    stick.library.corrections = vec![stick.correction(1, 3, What::Grid(Some(grid(125.0, 0.3))), 1)];
    stick.publish();
    stick.say(5, 4, What::Grid(Some(grid(125.0, 0.3))), 1);
    assert_eq!(stick.doubts(), json!([]), "both say the same");
    stick.say(6, 2, What::Grid(Some(grid(126.0, 0.3))), 1);
    let (_, report) = stick.play(&["night"]);
    assert_eq!(report["track"]["grid"]["bpm"], 125.0, "the largest count comes first");
    assert_eq!(report["track"]["grid"]["doubts"], json!(["disagreement"]));
    assert!(stick.deck_in("", &["find", "stick"]).out.contains("125.00*?"));
    let (text, _) = stick.play(&["--bpm", "100", "--first", "0", "night"]);
    assert!(text.contains("two devices"), "{text}");
    // One of them wants what the program found.
    stick.say(6, 9, What::Found(Field::Grid), 1);
    let (_, report) = stick.play(&["night"]);
    let grid = &report["track"]["grid"];
    assert_eq!((&grid["bpm"], &grid["from"]), (&json!(120.0), &json!("program")));
    assert_eq!(grid["doubts"], json!(["disagreement"]));
}

/// Rule C7: nothing is ever chosen in silence.
#[test]
fn a_disagreement_is_also_told_when_no_beat_counts_first() {
    let stick = Stick::night();
    stick.say(5, 1, What::Grid(Some(grid(125.0, 0.3))), 1);
    stick.say(6, 2, What::Grid(None), 1);
    let (text, report) = stick.play(&["night"]);
    assert_eq!((&report["track"]["grid"], &report["stick"]["disagreement"]), (&json!(null), &json!(true)));
    assert!(text.contains("two devices"), "nobody hears that another device has beats: {text}");
    // Beats from the options don't hide it either.
    let (text, _) = stick.play(&["--bpm", "100", "--first", "0", "night"]);
    assert!(text.contains("two devices"), "{text}");
    let find = stick.deck_in("", &["find", "stick"]);
    assert!(find.out.contains("-?"), "{}", find.out);
}

#[test]
fn a_correction_of_a_song_that_isnt_there_changes_nothing() {
    let stick = Stick::night();
    let one = stick.correction(5, 1, What::Grid(Some(grid(125.0, 0.3))), 1);
    corrections::add(&stick.ready, &Correction { id: AudioId([9; 16]), ..one }).unwrap();
    let (_, report) = stick.play(&["night"]);
    assert_eq!((&report["track"]["grid"]["bpm"], &report["stick"]["lost_corrections"]), (&json!(120.0), &json!(0)));
}

#[test]
fn beats_at_the_limits_arrive_as_they_are() {
    for (bpm, first) in [(1.0, 0.0), (1000.0, 0.0), (120.0, 1e6), (1000.0, 1e6), (99.999_999, 0.499_999)] {
        let stick = Stick::new(&[("ab12", "Night", Some(grid(bpm, first)))]);
        let wanted = json!({"bpm": bpm, "first": first, "bar": true, "from": "program", "doubts": []});
        assert_eq!(stick.play(&["night"]).1["track"]["grid"], wanted);
    }
}

/// The library knows beats, and the deck can't use them.
#[test]
fn beats_that_never_come_in_the_track_are_not_called_unknown() {
    let stick = Stick::new(&[("ab12", "Night", Some(grid(1.0, 30.0)))]);
    let (text, report) = stick.play(&["night"]);
    assert_eq!((&report["track"]["grid"], &report["stick"]["file"]), (&json!(null), &json!("whole")));
    assert!(!text.contains("has no known beats"), "{text}");
    assert_eq!(report["stick"]["why_no_grid"], "unusable", "the report doesn't say why there are no beats");
    assert!(text.contains("Beats: none. The beats are known, but"), "{text}");
    // Beats from the options, for a song that the Mac never looked at.
    let bare = Stick::new(&[("ab12", "Night", None)]);
    let (text, report) = bare.play(&["--bpm", "1", "--first", "30", "night"]);
    assert_eq!(report["track"]["grid"], json!(null));
    assert!(text.contains("Beats: none. The beats are known, but"), "{text}");
}

#[test]
fn one_option_alone_takes_the_rest_from_the_stick() {
    let stick = Stick::night();
    let given = |options: &[&str]| stick.play(&[options, &["night"]].concat()).1["track"]["grid"].clone();
    let wanted = |bpm, first, bar| json!({"bpm": bpm, "first": first, "bar": bar, "from": "options", "doubts": []});
    assert_eq!(given(&["--bpm", "100"]), wanted(100.0, 0.1, true));
    assert_eq!(given(&["--first", "0.2"]), wanted(120.0, 0.2, false));
    let bare = Stick::new(&[("ab12", "Night", None)]);
    assert!(bare.refuses(&["--first", "0.2", "night"]).contains("--bpm"));
}

/// Rule C8: changing only the tempo doesn't take the warning about the first beat away.
#[test]
fn a_tempo_alone_keeps_the_doubt_about_the_first_beat() {
    let mut stick = Stick::night();
    stick.library.decoder = 2;
    stick.publish();
    let (_, report) = stick.play(&["--bpm", "100", "night"]);
    assert_eq!(report["track"]["grid"]["doubts"], json!(["decoder"]), "the first beat still comes from the library");
}

#[test]
fn songs_are_found_by_words_or_by_number_and_never_guessed() {
    let stick = Stick::new(&[
        ("11aa1", "Twin", None),
        ("22bb2", "Twin", None),
        ("33cc3", "1999", Some(grid(120.0, 0.0))),
        ("1999", "Deadbeef", None),
        ("deadbeef", "\u{c9}t\u{e9} d\u{2019}Or", None),
        ("44dd4", "", None),
        ("55ee5", "One\u{1b}[31m\u{9b}Two\n\u{7}", None),
        ("66ff6", "!!!", None),
        ("77aa7", "Left\u{202e}Right", None),
    ]);
    let plays = |words: &[&str], title: &str| {
        let (text, _) = stick.play(words);
        assert!(text.contains(&format!("Song:  {title}\n")), "{words:?}: {text}");
        assert!(!text.contains(|sign: char| sign.is_control() && sign != '\n'), "{text:?}");
    };
    plays(&["11aa"], "Twin");
    plays(&["22BB2"], "Twin");
    plays(&["ete", "--block", "128", "dor"], "\u{c9}t\u{e9} d\u{2019}Or");
    plays(&["E\u{301}T\u{c9}"], "\u{c9}t\u{e9} d\u{2019}Or");
    plays(&["44dd"], "(no name)");
    plays(&["two one"], "One [31m Two");
    plays(&["66ff"], "!!!");
    // Without the sign that turns the text around.
    plays(&["77aa"], "LeftRight");
    plays(&["--", "ete", "-", "dor"], "\u{c9}t\u{e9} d\u{2019}Or");
    // The whole number says exactly one, whatever the titles are.
    plays(&[&format!("{:0<32}", "1999")], "Deadbeef");
    plays(&[&format!("{:0<32}", "deadbeef")], "\u{c9}t\u{e9} d\u{2019}Or");
    for (words, says) in [
        (&["twin"][..], "2 songs fit 'twin'"),
        (&["1999"], "2 songs fit '1999'"),
        (&["deadbeef"], "2 songs fit 'deadbeef'"),
        (&["11a"], "no song on the stick fits '11a'"),
        (&["twin", "99"], "no song on the stick fits"),
        (&["!!!"], "no song on the stick fits '!!!'"),
        (&[""], "no song on the stick fits ''"),
        (&["x\u{1b}[31m"], "no song on the stick fits 'x?[31m'"),
        (&[&format!("{:0<32}", "ffff")], "no song on the stick fits"),
        (&[], "it needs a song of the stick"),
    ] {
        let text = stick.refuses(words);
        assert!(text.contains(says) && !text.contains('\u{1b}'), "{words:?}: {text}");
    }
    let all = stick.deck_in("", &["find", "stick"]);
    assert!(all.code == Some(0) && all.out.contains("9 songs") && !all.out.contains('\u{1b}'), "{}", all.all());
}

/// `find` shows "Artist - Title", so that is what one types.
#[test]
fn a_name_can_be_typed_as_find_shows_it() {
    let mut stick = Stick::night();
    stick.library.songs[0].artist = "Zorvane".into();
    stick.publish();
    assert!(stick.deck_in("", &["find", "stick"]).out.contains("Zorvane - Night"));
    stick.play(&["Zorvane", "-", "Night"]);
}

#[test]
fn music_that_isnt_what_the_mac_wrote_gets_no_beats() {
    let stick = Stick::night();
    let file = stick.path("DECKS/MUSIC/0.wav");
    let good = fs::read(&file).unwrap();
    let other = wav(RATE, 2, places(5_000_000, FRAMES).as_flattened());
    assert_eq!(good.len(), other.len());
    for bytes in [&good[..good.len() / 2], &other] {
        fs::write(&file, bytes).unwrap();
        let (text, report) = stick.play(&["night"]);
        let why = (&report["track"]["grid"], &report["stick"]["file"], &report["stick"]["why_no_grid"]);
        assert_eq!(why, (&json!(null), &json!("changed"), &json!("file_changed")));
        assert!(text.contains("isn't what the Mac wrote"), "{text}");
    }
    for bytes in [&b""[..], b"this is no music"] {
        fs::write(&file, bytes).unwrap();
        let text = stick.refuses(&["night"]);
        assert!(text.contains("'Night' on the stick") && text.contains("--repair-files"), "{text}");
    }
    fs::remove_file(&file).unwrap();
    assert!(stick.refuses(&["night"]).contains("'Night' on the stick"));
    fs::create_dir(&file).unwrap();
    assert!(stick.refuses(&["night"]).contains("'Night' on the stick"));
}

/// `--bpm` alone then puts the first beat at 0, which is a place that nobody said.
#[test]
fn another_track_is_told_also_when_there_are_options() {
    let stick = Stick::night();
    let other = wav(RATE, 2, places(5_000_000, FRAMES).as_flattened());
    fs::write(stick.path("DECKS/MUSIC/0.wav"), other).unwrap();
    for options in [&["--bpm", "120", "--first", "0.1"][..], &["--bpm", "120"]] {
        let (text, report) = stick.play(&[options, &["night"]].concat());
        assert_eq!(report["stick"]["file"], "changed");
        assert!(text.contains("isn't what the Mac wrote"), "{options:?} play another track in silence: {text}");
    }
}

/// 125 beats per minute, the first one at 0.3 s.
fn steady() -> Vec<[f32; 2]> {
    kicks(RATE, 20 * RATE as usize, &(0..41).map(|beat| f64::from(14_400 + beat * 23_040)).collect::<Vec<_>>())
}

#[test]
fn the_player_only_looks_for_beats_that_nobody_knows_anything_about() {
    let owner = grid(130.0, 0.2);
    // What the stick says, and what `--beats find` does then. The kicks are the same each time.
    let play = |found: Option<Grid>, doubt: bool, said: &[What]| {
        let mut stick = Stick::new(&[("ab12", "Night", found)]);
        stick.library.songs[0].beats_doubt = doubt;
        stick.sound(0, &steady());
        for (at, what) in said.iter().enumerate() {
            stick.say(at as u32 + 5, at as u64 + 1, *what, 1);
        }
        // `play` makes sure that nothing on the stick changes.
        let before = stick.play(&["night"]).1;
        assert_eq!(before["search"], json!(null));
        let (text, after) = stick.play(&["--beats", "find", "night"]);
        let answer = after["search"]["answer"].as_str().unwrap().to_string();
        assert_eq!(after["stick"]["why_no_grid"], before["stick"]["why_no_grid"]);
        if answer != "sure" {
            assert_eq!((&after["track"], &after["sound"]), (&before["track"], &before["sound"]), "{answer}");
            assert_eq!(after["search"]["found"], json!(null));
        }
        (answer, after["track"]["grid"].clone(), text)
    };
    let (answer, found, text) = play(None, false, &[]);
    assert_eq!((answer.as_str(), &found["from"], &found["doubts"]), ("sure", &json!("player"), &json!(["bar"])));
    assert!((found["bpm"].as_f64().unwrap() - 125.0).abs() < 0.01, "{found}");
    for says in ["The Mac hasn't looked for the beats", "Search: the player looks", "found by the player"] {
        assert!(text.contains(says), "{says}: {text}");
    }

    let known = |(answer, found, _): (String, Value, String), bpm: f64, from: &str| {
        assert_eq!((answer.as_str(), &found["bpm"], &found["from"]), ("known", &json!(bpm), &json!(from)));
    };
    known(play(Some(grid(120.0, 0.1)), false, &[]), 120.0, "program");
    known(play(Some(grid(120.0, 0.1)), true, &[]), 120.0, "program");
    known(play(Some(grid(120.0, 0.1)), false, &[What::Grid(Some(owner))]), 130.0, "owner");
    known(play(None, false, &[What::Grid(Some(owner))]), 130.0, "owner");

    let left_out = |(answer, found, text): (String, Value, String), says: &str| {
        assert_eq!((answer.as_str(), found), ("left_out", json!(null)), "{says}");
        assert!(text.contains(says) && text.contains("Search: left out"), "{says}: {text}");
    };
    left_out(play(None, true, &[]), "The Mac found no steady beat");
    left_out(play(None, false, &[What::Grid(None)]), "You said that this song has no steady beat");
    left_out(play(Some(grid(120.0, 0.1)), false, &[What::Grid(None)]), "You said that this song has no steady beat");
    // One player has beats for it, and the other one took its own word back. The owner has to choose first.
    left_out(play(None, false, &[What::Grid(Some(owner)), What::Found(Field::Grid)]), "two devices");
}

#[test]
fn the_player_doesnt_look_for_beats_in_another_file_than_the_mac_wrote() {
    let mut stick = Stick::new(&[("ab12", "Night", None)]);
    stick.sound(0, &steady());
    let file = stick.path("DECKS/MUSIC/0.wav");
    let mut other = fs::read(&file).unwrap();
    *other.last_mut().unwrap() ^= 1;
    fs::write(&file, other).unwrap();
    let (text, report) = stick.play(&["--beats", "find", "night"]);
    assert_eq!((&report["search"]["answer"], &report["track"]["grid"]), (&json!("left_out"), &json!(null)));
    assert!(text.contains("isn't what the Mac wrote"), "{text}");
}

/// What is damaged could have been the word of the owner about this song.
#[test]
fn the_player_doesnt_look_for_beats_when_a_part_of_the_stick_is_damaged() {
    let find = |stick: &Stick| {
        let (text, report) = stick.play(&["--beats", "find", "night"]);
        assert_eq!(report["stick"]["why_no_grid"], "not_prepared");
        (text, report["search"]["answer"].as_str().unwrap().to_string())
    };
    let raw = || {
        let mut stick = Stick::new(&[("ab12", "Night", None)]);
        stick.sound(0, &steady());
        stick
    };
    let stick = raw();
    assert_eq!(find(&stick).1, "sure");
    stick.say(5, 1, What::Grid(None), 1);
    damage(&stick.path("DECKS/00000005.C1"));
    damage(&stick.path("DECKS/00000005.C2"));
    let (text, answer) = find(&stick);
    assert!(answer == "left_out" && text.contains("can't be read any more"), "{answer}: {text}");

    let mut stick = raw();
    stick.publish();
    assert_eq!(find(&stick).1, "sure");
    // The third library is the newest one, and the second one knows this file too.
    damage(&stick.path("DECKS/LIBRARY.3"));
    let (text, answer) = find(&stick);
    assert!(answer == "left_out" && text.contains("newest library on the stick is damaged"), "{answer}: {text}");
}

#[test]
fn nothing_is_written_into_our_folder_by_any_way() {
    let stick = Stick::night();
    let link = |to: &str, name: &str| std::os::unix::fs::symlink(to, stick.folder.path(name)).unwrap();
    link("stick/DECKS", "folder");
    link("stick/DECKS/LIBRARY.1", "file");
    for option in ["--save", "--json"] {
        for path in ["stick/DECKS/new", "stick/../stick/./DECKS/MUSIC/new", "folder/new", "folder/MUSIC/0.wav", "file"]
        {
            let text = stick.refuses(&[option, path, "night"]);
            assert!(text.contains("DECKS of the stick") || text.contains("would write over"), "{path}: {text}");
        }
        for path in ["new", "MUSIC/new", "MUSIC/0.wav", "../DECKS/new"] {
            let args = ["run", "--runs", "1", "--script", "../../short.txt", "--stick", "..", option, path, "night"];
            let done = stick.deck_in("stick/DECKS", &args);
            assert_eq!(done.code, Some(2), "{path}: {}", done.all());
        }
    }
}

/// `canonicalize` fails for a link to a file that isn't there yet, and opening it makes that file.
#[test]
fn a_link_to_a_new_file_in_our_folder_is_refused() {
    let stick = Stick::night();
    std::os::unix::fs::symlink("stick/DECKS/new.wav", stick.folder.path("link.wav")).unwrap();
    for option in ["--save", "--json"] {
        assert!(stick.refuses(&[option, "link.wav", "night"]).contains("DECKS of the stick"));
    }
    // FAT32 and exFAT have no second names for a file, but an ordinary folder can be a stick too.
    fs::hard_link(stick.path("DECKS/LIBRARY.1"), stick.folder.path("second.json")).unwrap();
    for option in ["--save", "--json"] {
        assert!(stick.refuses(&[option, "second.json", "night"]).contains("one name"));
    }
}

#[test]
fn the_json_never_says_which_song_it_was() {
    let mut stick = Stick::new(&[("abcdef12", "Quietowl", Some(grid(120.0, 0.1)))]);
    stick.library.songs[0].artist = "Loudheron".into();
    stick.publish();
    let done = stick.deck_in("", &stick.options(&["--json", "-", "quietowl"]));
    let report: Value = serde_json::from_str(&done.out).expect("only JSON on the output");
    assert!(done.err.contains("Loudheron - Quietowl"), "{}", done.err);
    let text = report.to_string().to_lowercase();
    for secret in ["quietowl", "loudheron", "abcdef", "music", "stick/", "0.wav"] {
        assert!(!text.contains(secret), "{secret}: {text}");
    }
}

#[test]
fn without_a_stick_the_beats_come_from_the_old_places() {
    let folder = Folder::new();
    let track = folder.track("track.wav", RATE, &places(0, FRAMES));
    let script = folder.write("short.txt", "0.05 play\n0.1 end\n");
    let grid = |track: &str, options: &[&str]| {
        let report = report(&folder, track, &[&["--runs", "1", "--script", &script], options].concat()).1;
        assert_eq!(report["stick"], json!(null));
        report["track"]["grid"].clone()
    };
    let wanted = |bpm, first, from: &str| json!({"bpm": bpm, "first": first, "bar": false, "from": from, "doubts": []});
    assert_eq!(grid(&track, &[]), json!(null));
    assert_eq!(grid(&track, &["--bpm", "90"]), wanted(90.0, 0.0, "options"));
    assert!(refused(&["run", "--first", "0.2", &track]).err.contains("'--first' needs '--bpm' too"));
    folder.write("track.wav.beats.txt", "bpm 97.5\nfirst 0.2\n");
    assert_eq!(grid(&track, &[]), wanted(97.5, 0.2, "beats_file"));
    assert_eq!(grid(&track, &["--bpm", "90"]), wanted(90.0, 0.2, "options"));
    assert_eq!(grid(&track, &["--first", "0.3"]), wanted(97.5, 0.3, "options"));
    assert_eq!(grid("made-up:1", &[]), wanted(120.0, 0.0, "made_up"));
    assert_eq!(grid("made-up:1", &["--first", "0.3"]), wanted(120.0, 0.3, "options"));
    folder.write("track.wav.beats.txt", "nonsense");
    refused(&["run", &track]);
    assert_eq!(grid(&track, &["--bpm", "90", "--first", "0.1"]), wanted(90.0, 0.1, "options"));
}

/// As before `--stick` came: the track was opened first, and the files only after that.
#[test]
fn a_track_that_cant_be_played_leaves_no_empty_files() {
    let folder = Folder::new();
    let (json, sound) = (folder.path("new.json"), folder.path("new.wav"));
    refused(&["run", "--json", &json, "--save", &sound, &folder.path("missing.wav")]);
    assert!(!exists(&json) && !exists(&sound), "it left an empty file behind");
}
