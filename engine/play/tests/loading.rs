//! Songs that come from a slow stick, from one that is pulled out, and files that are exchanged. The real program plays
//! them on the real clock, with a pretend stick in front of it: `tools/stick.c`. All sounds are made here.
#![cfg(target_os = "linux")]

mod tools;

use deck_bench::tracks::places;
use decks_store::{Ready, publish};
use decks_types::{AudioId, Damage, Grid, Library, Song};
use serde_json::{Value, json};
use std::fs;
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;
use tools::*;

/// Of a WAV file with 32-bit floats.
const BYTES_PER_SECOND: u64 = RATE as u64 * 8;

/// The pretend stick, built once.
fn pretend() -> &'static str {
    static BUILT: OnceLock<(Folder, String)> = OnceLock::new();
    let (_, path) = BUILT.get_or_init(|| {
        let folder = Folder::new();
        let to = folder.path("stick.so");
        let from = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/tools/stick.c");
        let built = Command::new("cc")
            .args(["-shared", "-fPIC", "-O1", "-o", &to, from, "-ldl", "-lpthread"])
            .output()
            .expect("a C compiler, which Rust needs too");
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        (folder, to)
    });
    path
}

struct Stick {
    folder: Folder,
    library: Library,
}

impl Stick {
    /// Songs with a name and a number of seconds. Each frame says where it is, see `SONG`.
    /// The Mac has found 120 beats per minute in each, with a beat at 0.
    fn new(songs: &[(&str, u64)]) -> Stick {
        let folder = Folder::new();
        fs::create_dir_all(folder.path("stick/DECKS/MUSIC")).unwrap();
        let mut stick = Stick { folder, library: Library { stick: 7, decoder: 1, ..Library::default() } };
        for (at, (title, seconds)) in songs.iter().enumerate() {
            let file = sound(at as u64 * SONG, *seconds);
            let place = format!("DECKS/MUSIC/{at}.wav");
            fs::write(stick.file(at), &file).unwrap();
            stick.library.songs.push(Song {
                id: AudioId([at as u8 + 1; 16]),
                place,
                size: file.len() as u64,
                sum: *blake3::hash(&file).as_bytes().first_chunk().unwrap(),
                title: title.to_string(),
                artist: String::new(),
                album: String::new(),
                genre: String::new(),
                seconds: *seconds as f64,
                found_grid: Some(Grid { bpm: 120.0, first: 0.0, bar: true }),
                beats_doubt: false,
                bar_doubt: false,
                found_key: None,
                key_doubt: false,
                damage: Damage::default(),
                added: 0,
            });
        }
        stick.library.number = 1;
        let ready = Ready::test_folder(stick.folder.path("stick").as_ref()).unwrap();
        publish(&ready, &stick.library).unwrap();
        stick
    }

    fn file(&self, song: usize) -> String {
        self.folder.path(&format!("stick/DECKS/MUSIC/{song}.wav"))
    }

    /// Plays the song "Night" in real time from a stick that behaves like this.
    #[track_caller]
    fn play(&self, script: &str, stick: &[(&str, u64)], options: &[&str]) -> Played {
        let (script, saved, json) =
            (self.folder.write("script.txt", script), self.folder.path("sound.wav"), self.folder.path("report.json"));
        let mut command = Command::new(env!("CARGO_BIN_EXE_deck-play"));
        command
            .args(["run", "--to", "clock", "--priority", "0", "--script", &script, "--save", &saved, "--json", &json])
            .args(options)
            .args(["--stick", &self.folder.path("stick"), "night"])
            .env("LD_PRELOAD", pretend())
            .env("STICK_DIR", fs::canonicalize(self.folder.path("stick/DECKS/MUSIC")).unwrap());
        for (name, value) in stick {
            command.env(name, value.to_string());
        }
        let done = finish(&mut command, Input::Closed, Duration::from_secs(60)).expect("it hangs");
        assert!(matches!(done.code, Some(0 | 1)) && !done.all().contains("panicked"), "{}", done.all());
        let report: Value = serde_json::from_str(&fs::read_to_string(&json).unwrap()).unwrap();
        assert_eq!(report["missing_frames"], 0, "the sound had to wait for the stick");
        let (_, sound) = read_wav(&fs::read(&saved).unwrap());
        Played { done, report, sound }
    }
}

/// The places of a song begin so many after those of the song before it.
const SONG: u64 = 1_000_000;

fn sound(from: u64, seconds: u64) -> Vec<u8> {
    wav(RATE, 2, places(from, (seconds * u64::from(RATE)) as usize).as_flattened())
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or_else(|| panic!("{value} is no number"))
}

/// The long pieces, as a song and a second in it.
fn heard(played: &Played) -> Vec<(u64, f64)> {
    let long = pieces(&played.sound).into_iter().filter(|piece| piece.frames > u64::from(RATE) / 20);
    long.map(|piece| (piece.place / SONG, (piece.place % SONG) as f64 / f64::from(RATE))).collect()
}

#[test]
fn a_song_plays_while_the_rest_is_read_and_its_beats_come_after_the_last_byte() {
    // 20 seconds are 7.7 MB, so the stick needs 0.77 s for them.
    let stick = Stick::new(&[("Night", 20)]);
    let script = "0 play\n0.3 jump 1\n1.5 jump 1\n2 end\n";
    let played = stick.play(script, &[("STICK_SPEED", 10)], &[]);
    let load = &played.report["loads"][0];
    assert!(number(&load["first_sound_ms"]) < 400.0, "{load}");
    assert!((700.0..2000.0).contains(&number(&load["read_ms"])), "{load}");
    assert!((0.2..1.4).contains(&number(&load["beats_at"])), "{load}");
    assert_eq!((&load["file"], &load["on_deck_at"]), (&json!("whole"), &json!(0.0)));
    assert_eq!(played.report["track"]["grid"]["from"], "program");
    assert_eq!(played.report["stick"]["file"], "whole");
    // Without beats, a jump of one beat does nothing. With them, it goes on half a second later in the song.
    let heard = heard(&played);
    let [(0, first), (0, second)] = heard[..] else { panic!("{heard:?}") };
    assert!(first < 0.05 && (1.9..2.2).contains(&second), "{heard:?}");
    assert!(played.done.out.contains("while it plays, as soon as the whole file was compared"), "{}", played.done.out);
    assert!(played.done.out.contains("120.00 BPM"), "{}", played.done.out);
}

#[test]
fn a_file_that_the_mac_didnt_write_plays_and_never_gets_the_beats() {
    let stick = Stick::new(&[("Night", 20)]);
    // Of the same length, so nobody can know it before the last byte.
    fs::write(stick.file(0), sound(5 * SONG, 20)).unwrap();
    let played = stick.play("0 play\n1.5 jump 1\n2 end\n", &[("STICK_SPEED", 10)], &[]);
    let heard = heard(&played);
    assert!(matches!(heard[..], [(5, from)] if from < 0.05), "a jump by beats that belong to another song: {heard:?}");
    let report = &played.report;
    assert_eq!((&report["stick"]["file"], &report["track"]["grid"]), (&json!("changed"), &json!(null)));
    assert_eq!(
        (&report["stick"]["why_no_grid"], &report["loads"][0]["beats_at"]),
        (&json!("file_changed"), &json!(null))
    );
    assert!(played.done.out.contains("isn't what the Mac wrote"), "{}", played.done.out);
}

#[test]
fn the_song_before_plays_until_the_next_one_can_sound() {
    let stick = Stick::new(&[("Night", 3), ("Day", 20)]);
    let played = stick.play("0 play\n0.5 load day\n1.5 play\n3 end\n", &[("STICK_SPEED", 5)], &[]);
    let load = &played.report["loads"][1];
    // One second of it is 0.4 MB, and that takes 0.08 s.
    let waits = number(&load["on_deck_at"]) - number(&load["at"]);
    assert!((0.05..0.6).contains(&waits), "{load}");
    let (heard, pieces) = (heard(&played), pieces(&played.sound));
    let [(0, first), (1, second)] = heard[..] else { panic!("{heard:?}") };
    assert!(first < 0.05 && second < 0.05, "{heard:?}");
    let night =
        pieces.iter().filter(|piece| piece.place < SONG).map(Piece::end).max().unwrap() as f64 / f64::from(RATE);
    assert!(night + 0.06 > number(&load["on_deck_at"]), "Night stops at {night} s: {load}");
    assert_eq!(load["file"], "whole");
}

#[test]
fn a_stick_that_goes_before_the_next_song_can_sound_leaves_the_old_one_playing() {
    let stick = Stick::new(&[("Night", 3), ("Day", 20)]);
    // All of Night, and half a second of Day.
    let gone = 3 * BYTES_PER_SECOND + BYTES_PER_SECOND / 2;
    let script = "0 play\n0.5 load day\n1.5 jump 1\n2 end\n";
    let played = stick.play(script, &[("STICK_SPEED", 5), ("STICK_GONE", gone)], &[]);
    let heard = heard(&played);
    let [(0, first), (0, second)] = heard[..] else { panic!("{heard:?}") };
    assert!(first < 0.05 && (1.9..2.2).contains(&second), "Night has its beats and goes on: {heard:?}");
    let load = &played.report["loads"][1];
    assert!(load["refused"].is_string() && load["on_deck_at"].is_null(), "{load}");
    assert!(played.done.out.contains("What was on the deck stayed there"), "{}", played.done.out);
    assert_eq!(played.report["stick"]["file"], "whole");
}

#[test]
fn a_stick_that_goes_while_a_song_plays_leaves_what_was_read_and_no_beats() {
    let stick = Stick::new(&[("Night", 20)]);
    let played =
        stick.play("0 play\n1 jump 1\n2 end\n", &[("STICK_SPEED", 10), ("STICK_GONE", 5 * BYTES_PER_SECOND)], &[]);
    let heard = heard(&played);
    assert!(matches!(heard[..], [(0, from)] if from < 0.05), "{heard:?}");
    let report = &played.report;
    assert_eq!((&report["stick"]["file"], &report["track"]["grid"]), (&json!("unreadable"), &json!(null)));
    assert_eq!(report["loads"][0]["cut"], true, "{report}");
    assert!(played.done.out.contains("can't be read to its end"), "{}", played.done.out);
    assert!(played.done.out.contains("stops before its own end"), "{}", played.done.out);
}

#[test]
fn a_stick_that_never_answers_again_stops_neither_the_song_nor_the_run() {
    let stick = Stick::new(&[("Night", 3), ("Day", 20)]);
    let gone = 3 * BYTES_PER_SECOND + 1000;
    let played = stick.play("0 play\n0.3 load day\n2 end\n", &[("STICK_SPEED", 20), ("STICK_HANG", gone)], &[]);
    let heard = heard(&played);
    assert!(matches!(heard[..], [(0, from)] if from < 0.05), "{heard:?}");
    let load = &played.report["loads"][1];
    assert!(load["refused"].is_null() && load["on_deck_at"].is_null() && load["left"] == false, "{load}");
    assert!(played.done.out.contains("the run was over before it could play"), "{}", played.done.out);
}

/// The run waits a while for the first file, because the report says which one it was. It doesn't wait for ever.
#[test]
fn a_first_song_that_is_never_read_to_its_end_plays_without_beats() {
    let stick = Stick::new(&[("Night", 20)]);
    let played = stick.play("0 play\n1 end\n", &[("STICK_SPEED", 20), ("STICK_HANG", 5 * BYTES_PER_SECOND)], &[]);
    let report = &played.report;
    assert!(matches!(heard(&played)[..], [(0, from)] if from < 0.05));
    assert_eq!((&report["stick"]["file"], &report["track"]["mark"]), (&json!("not_finished"), &json!("")));
    assert_eq!((&report["stick"]["why_no_grid"], &report["track"]["grid"]), (&json!("not_in_time"), &json!(null)));
}

#[test]
fn the_newest_choice_counts() {
    let stick = Stick::new(&[("Night", 3), ("Day", 20), ("Noon", 20)]);
    let script = "0 play\n0.5 load day\n0.52 load noon\n1.5 play\n2 end\n";
    // A second of a song needs 0.2 s.
    let played = stick.play(script, &[("STICK_SPEED", 2)], &["--bpm", "120", "--first", "0"]);
    let heard = heard(&played);
    let [(0, _), (2, from)] = heard[..] else { panic!("{heard:?}") };
    assert!(from < 0.05);
    let loads = &played.report["loads"];
    assert_eq!((&loads[1]["left"], &loads[1]["on_deck_at"]), (&json!(true), &json!(null)));
    assert_eq!(loads[2]["left"], false);
    // The options only say something about the song of the command line.
    assert_eq!(played.report["track"]["grid"]["from"], "options");
}

/// On the pretend clock, loading takes no time, and the same songs always make the same sound.
#[test]
fn a_song_that_cant_be_played_changes_no_number_of_the_sound() {
    let folder = Folder::new();
    let night = folder.track("night.wav", RATE, &places(0, 3 * RATE as usize));
    let day = folder.track("day.wav", RATE, &places(SONG, 3 * RATE as usize));
    let broken = folder.write("broken.wav", "this is no music");
    let missing = folder.path("missing.wav");
    let plain = play(&folder, &night, "0 play\n1 end\n", &[]);
    for name in [&broken, &missing] {
        let with = play(&folder, &night, &format!("0 play\n0.3 load {name}\n1 end\n"), &[]);
        assert!(with.sound == plain.sound, "{name} is heard");
        assert!(with.report["loads"][1]["refused"].is_string(), "{}", with.report["loads"]);
        assert!(with.done.out.contains("can't be played"), "{}", with.done.out);
    }
    // Each round begins with the song of the command line.
    let script = format!("0 play\n0.3 load {day}\n0.4 play\n1 end\n");
    let rounds = play(&folder, &night, &script, &["--seconds", "2", "--runs", "2"]);
    let songs: Vec<u64> = heard(&rounds).iter().map(|(song, _)| *song).collect();
    assert_eq!(songs, [0, 1, 0, 1]);
}

#[test]
fn a_script_with_a_song_that_isnt_on_the_stick_doesnt_start() {
    let stick = Stick::new(&[("Night", 1), ("Day", 1), ("Day", 1)]);
    for (name, says) in [("noon", "no song on the stick fits 'noon'"), ("day", "2 songs fit 'day'")] {
        let script = stick.folder.write("script.txt", format!("0 play\n0.1 load {name}\n0.5 end\n"));
        let stick = stick.folder.path("stick");
        let text = refused(&["run", "--script", &script, "--stick", &stick, "night"]).err;
        assert!(text.contains(says) && text.contains("the script can't load"), "{text}");
    }
}

#[test]
fn nothing_is_written_over_a_song_of_the_script() {
    let folder = Folder::new();
    let night = folder.track("night.wav", RATE, &places(0, RATE as usize));
    let day = folder.track("day.wav", RATE, &places(SONG, RATE as usize));
    let script = folder.write("script.txt", format!("0 play\n0.1 load {day}\n0.5 end\n"));
    let before = fs::read(&day).unwrap();
    for option in ["--save", "--json"] {
        let text = refused(&["run", "--script", &script, option, &day, &night]).err;
        assert!(text.contains("would write over"), "{text}");
    }
    assert!(fs::read(&day).unwrap() == before);
}
