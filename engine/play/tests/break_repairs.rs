//! A second attack: on the repairs that `break_loading.rs` asked for. All sounds are made here.
#![cfg(target_os = "linux")]

mod tools;

use deck_bench::tracks::places;
use serde_json::Value;
use std::fs;
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;
use tools::stick::{SONG, Stick, sound};
use tools::*;

/// The pretend stick of `tools/stick.c`, built once.
fn pretend() -> &'static str {
    static BUILT: OnceLock<(Folder, String)> = OnceLock::new();
    let (_, path) = BUILT.get_or_init(|| {
        let folder = Folder::new();
        let to = folder.path("stick.so");
        let from = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/tools/stick.c");
        let built = Command::new("cc")
            .args(["-shared", "-fPIC", "-O1", "-o", &to, from, "-ldl", "-lpthread"])
            .output()
            .expect("a C compiler");
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        (folder, to)
    });
    path
}

/// Plays a script on the real clock. What is under `slow` comes from a stick that behaves like `stick`.
#[track_caller]
fn live(folder: &Folder, slow: &str, script: &str, stick: &[(&str, u64)], song: &[&str]) -> Played {
    let script = folder.write("script.txt", script);
    let (saved, report) = (folder.path("sound.wav"), folder.path("report.json"));
    let mut command = Command::new(env!("CARGO_BIN_EXE_deck-play"));
    command.current_dir(folder.path("")).env("LD_PRELOAD", pretend());
    command.env("STICK_DIR", fs::canonicalize(folder.path(slow)).unwrap());
    command.envs(stick.iter().map(|(name, value)| (name, value.to_string())));
    command.args(["run", "--to", "clock", "--priority", "0", "--script", &script, "--save", &saved]);
    command.args(["--json", &report]).args(song);
    let done = finish(&mut command, Input::Closed, Duration::from_secs(40)).expect("it hangs");
    assert!(matches!(done.code, Some(0 | 1)) && !done.all().contains("panicked"), "{:?} {}", done.code, done.all());
    let report = serde_json::from_str(&fs::read_to_string(&report).unwrap()).unwrap();
    let (_, sound) = read_wav(&fs::read(&saved).unwrap());
    Played { done, report, sound }
}

#[track_caller]
fn night(stick: &Stick, script: &str, speed: &[(&str, u64)]) -> Played {
    let top = stick.folder.path("stick");
    live(&stick.folder, "stick/DECKS/MUSIC", script, speed, &["--stick", &top, "night"])
}

/// The long pieces: which song, from which second of it, and for how many seconds.
fn heard(played: &Played) -> Vec<(u64, f64, f64)> {
    let seconds = |frames: u64| frames as f64 / f64::from(RATE);
    let long = pieces(&played.sound).into_iter().filter(|piece| piece.frames > u64::from(RATE) / 20);
    long.map(|piece| (piece.place / SONG, seconds(piece.place % SONG), seconds(piece.frames))).collect()
}

/// Night and Day as files.
fn two() -> (Folder, String) {
    let folder = Folder::new();
    folder.track("day.wav", RATE, &places(SONG, 3 * RATE as usize));
    let night = folder.track("night.wav", RATE, &places(0, 3 * RATE as usize));
    (folder, night)
}

#[test]
fn a_made_up_song_that_was_left_never_takes_the_place_of_the_newest_choice() {
    let (folder, night) = two();
    let script = "0 play\n0.5 load made-up:5\n0.5 load day.wav\n0.9 play\n1.6 end\n";
    let played = live(&folder, ".", script, &[], &[&night]);
    assert!(matches!(heard(&played).last(), Some((1, ..))), "{:?}\n{:#}", heard(&played), played.report["loads"]);
}

#[test]
fn a_made_up_song_that_was_left_for_the_same_track_never_comes() {
    let (folder, night) = two();
    let played = live(&folder, ".", "0 play\n0.5 load made-up:5\n0.5 load\n0.9 play\n1.6 end\n", &[], &[&night]);
    assert!(matches!(heard(&played)[..], [_, (0, ..)]), "{:?}\n{:#}", heard(&played), played.report["loads"]);
}

#[test]
fn a_line_with_load_can_be_made_a_comment() {
    let (folder, night) = two();
    let script = folder.write("script.txt", "0 play\n#0.2 load day.wav\n0.5 end\n");
    let done = deck_play(&["run", "--script", &script, &night]);
    assert!(matches!(done.code, Some(0 | 1)), "{:?} {}", done.code, done.err);
}

/// The README: "`--json FILE` writes the numbers, without names, and never onto the stick of `--stick` or over a song".
#[test]
fn load_never_writes_anywhere_on_the_stick() {
    let stick = Stick::new(&[("Night", 1)]);
    let (top, to) = (stick.folder.path("stick"), stick.folder.path("stick/report.json"));
    let done = deck_play(&["load", "--stick", &top, "--json", &to, "night"]);
    assert!(!exists(&to), "a new file on the stick, and it ends with {:?}", done.code);
}

/// The README: "the stick stops working for the others".
#[test]
fn the_first_song_isnt_read_any_more_when_another_one_has_taken_its_place() {
    let day = |night_lasts: u64| {
        let stick = Stick::new(&[("Night", night_lasts), ("Day", 20)]);
        let played = night(&stick, "0 play\n0.1 load day\n3.5 end\n", &[("STICK_SPEED", 10)]);
        println!("{night_lasts}: {:#}", played.report["loads"]);
        let loads = &played.report["loads"];
        (loads[0]["read_ms"].as_f64(), loads[1]["on_deck_at"].as_f64(), loads[1]["read_ms"].as_f64().unwrap())
    };
    let (alone, beside) = (day(1), day(40));
    assert!(
        beside.2 < 1.3 * alone.2,
        "Day is whole after {} ms alone, and {} ms with a first song that nobody hears",
        alone.2,
        beside.2
    );
}

/// A deck with the keyboard has no rounds, so nobody can ever hear the first song again.
#[test]
fn with_the_keyboard_the_first_song_isnt_read_any_more_either() {
    let stick = Stick::new(&[("Night", 100), ("Day", 20)]);
    let (top, json) = (stick.folder.path("stick"), stick.folder.path("keys.json"));
    let line = format!("'{}' keys --to clock --stick '{top}' --json '{json}' night", env!("CARGO_BIN_EXE_deck-play"));
    let mut terminal = Command::new("script")
        .args(["-q", "-e", "-c", &line, "/dev/null"])
        .envs([("TERM", "xterm"), ("SHELL", "/bin/sh"), ("LD_PRELOAD", pretend()), ("STICK_SPEED", "10")])
        .env("STICK_DIR", fs::canonicalize(stick.folder.path("stick/DECKS/MUSIC")).unwrap())
        .stdin(std::process::Stdio::piped())
        .stdout(fs::File::create(stick.folder.path("screen")).unwrap())
        .spawn()
        .unwrap();
    let mut keys = terminal.stdin.take().unwrap();
    // Nothing plays, so one press is enough. Night has 38 MB, and Day 7.7.
    for (after, key) in [(1200, "."), (4500, "\x1b")] {
        std::thread::sleep(Duration::from_millis(after));
        std::io::Write::write_all(&mut keys, key.as_bytes()).unwrap();
    }
    assert!(wait(&mut terminal, Duration::from_secs(20)).is_some(), "it doesn't end");
    let report: Value = serde_json::from_str(&fs::read_to_string(&json).unwrap()).unwrap();
    let loads = &report["loads"];
    let screen = fs::read_to_string(stick.folder.path("screen")).unwrap();
    assert!(loads[1]["on_deck_at"].is_number(), "{loads:#}\n{}", &screen[..screen.len().min(1500)]);
    assert!(loads[0]["read_ms"].is_null(), "Night left the deck, and all of it was read: {loads:#}");
}

/// The README: "When it is damaged, or another track lies there under its name, it plays without beats, and a note says so".
#[test]
fn a_note_says_that_a_song_of_the_script_isnt_what_the_mac_wrote() {
    let stick = Stick::new(&[("Night", 2), ("Day", 2)]);
    fs::write(stick.file(1), sound(5 * SONG, 2)).unwrap();
    let played = night(&stick, "0 play\n0.3 load day\n0.6 play\n1.2 end\n", &[]);
    assert_eq!(played.report["loads"][1]["file"], "changed");
    assert!(played.done.all().contains("isn't what the Mac wrote"), "{}", played.done.all());
}

#[test]
fn compare_notices_a_song_that_could_be_played_only_once() {
    let folder = Folder::new();
    let night = folder.track("night.wav", RATE, &places(0, RATE as usize));
    let day = folder.path("day.wav");
    let script = folder.write("script.txt", format!("0 play\n0.2 load {day}\n0.3 play\n0.9 end\n"));
    let reports = [true, false].map(|good| {
        if good {
            folder.track("day.wav", RATE, &places(SONG, RATE as usize));
        } else {
            fs::remove_file(&day).unwrap();
        }
        let json = folder.path(&format!("{good}.json"));
        assert!(matches!(deck_play(&["run", "--script", &script, "--json", &json, &night]).code, Some(0 | 1)));
        json
    });
    let done = deck_play(&["compare", &reports[0], &reports[1]]);
    assert!(done.code == Some(2) || done.all().contains("Warning: not the same"), "{:?} {}", done.code, done.out);
}

/// With other beats, a loop of the second song is another one.
#[test]
fn compare_notices_other_beats_of_a_song_behind_a_load() {
    let folder = Folder::new();
    let night = folder.track("night.wav", RATE, &places(0, RATE as usize));
    let day = folder.track("day.wav", RATE, &places(SONG, RATE as usize));
    let script = folder.write("script.txt", format!("0 play\n0.2 load {day}\n0.3 play\n0.4 loop 1/4\n0.9 end\n"));
    let reports = [120, 90].map(|bpm| {
        folder.write("day.wav.beats.txt", format!("bpm {bpm}\nfirst 0\n"));
        let json = folder.path(&format!("{bpm}.json"));
        assert!(matches!(deck_play(&["run", "--script", &script, "--json", &json, &night]).code, Some(0 | 1)));
        json
    });
    let done = deck_play(&["compare", &reports[0], &reports[1]]);
    assert!(done.code == Some(2) || done.all().contains("Warning: not the same"), "{:?} {}", done.code, done.out);
}

// What holds.

#[test]
fn numbers_stay_right_with_rounds_runs_refused_songs_and_the_same_song_twice() {
    let folder = Folder::new();
    let track = |name: &str, song: u64| folder.track(name, RATE, &places(song * SONG, RATE as usize));
    let (night, day, noon) = (track("night.wav", 0), track("day.wav", 1), track("noon.wav", 2));
    let bad = folder.write("bad.wav", "no music");
    let script = format!(
        "0 play\n0.2 load {day}\n0.3 play\n0.4 load {bad}\n0.5 load {noon}\n0.6 play\n0.7 load {day}\n0.8 play\n1 end\n"
    );
    let played = play(&folder, &night, &script, &["--runs", "3", "--seconds", "2.5"]);
    let at: Vec<Value> =
        played.report["loads"].as_array().unwrap().iter().map(|load| load["on_deck_at"].clone()).collect();
    assert_eq!(at, [Value::from(0.0), Value::from(0.2), Value::Null, Value::from(0.5)]);
    let songs: Vec<u64> = heard(&played).iter().map(|(song, ..)| *song).collect();
    assert_eq!(songs, [0, 1, 2, 1, 0, 1, 2, 1, 0, 1], "{:?}", heard(&played));
}

/// Loads at random moments from a slow stick, with a file that is no music and one that is changed. The last choice comes.
#[test]
fn after_any_choices_the_newest_one_plays_to_its_end() {
    std::thread::scope(|runs| {
        for seed in 1..=8_u64 {
            runs.spawn(move || {
                let stick = Stick::new(&[("Night", 4), ("Day", 2), ("Noon", 4), ("Dawn", 4)]);
                fs::write(stick.file(2), vec![7; 1_536_044]).unwrap();
                fs::write(stick.file(3), sound(5 * SONG, 4)).unwrap();
                let mut random = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                let mut next = |most: u64| {
                    random ^= random << 13;
                    random ^= random >> 7;
                    random ^= random << 17;
                    random % most
                };
                let mut script = String::from("0 play\n1.1 load day\n2.4 play\n5 end\n");
                for _ in 0..25 {
                    let what = ["load day", "load noon", "load dawn", "load", "play", "load night"];
                    script += &format!("{:.3} {}\n", 0.05 + next(1000) as f64 / 1000.0, what[next(6) as usize]);
                }
                let played = night(&stick, &script, &[("STICK_SPEED", [8, 20][next(2) as usize])]);
                let heard = heard(&played);
                assert!(
                    matches!(heard.last(), Some((1, from, lasts)) if *from < 0.05 && *lasts > 1.9),
                    "seed {seed}: {heard:?}\n{script}\n{:#}",
                    played.report["loads"]
                );
                let loads = played.report["loads"].as_array().unwrap();
                assert!(loads.last().unwrap()["beats_at"].is_number(), "seed {seed}");
            });
        }
    });
}

/// Its end isn't known yet when it leaves. The thread that presses the buttons once freed it then, and that made 15 presses
/// late. The moment is some milliseconds wide, so this looks for it. Other work on the computer can make a few late too.
#[test]
fn no_press_is_late_when_a_long_song_leaves_the_deck_just_before_its_last_piece_is_decoded() {
    let (folder, night) = two();
    let bytes = 900 * RATE * 4;
    let mut head = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x80\xbb\0\0\0\xee\x02\0\x04\0\x10\0data".to_vec();
    head[4..8].copy_from_slice(&(bytes + 36).to_le_bytes());
    head.extend(bytes.to_le_bytes());
    let long = folder.write("long.wav", head);
    fs::File::options().write(true).open(&long).unwrap().set_len(u64::from(bytes) + 44).unwrap();
    let run = |at: f64| {
        let presses: String = (0..200).map(|n| format!("{:.4} tempo {}\n", at + 0.001 * f64::from(n), n % 5)).collect();
        let script = format!("0 play\n0.1 load {long}\n{at:.4} load day.wav\n{presses}{:.3} end\n", at + 0.3);
        let played = live(&folder, ".", &script, &[], &[&night]);
        let whole = played.report["loads"][1]["whole_ms"].as_f64();
        (whole, played.report["late"]["presses"].as_u64().unwrap(), played.report["loads"][2]["on_deck_at"].as_f64())
    };
    let whole = run(2.5).0.unwrap() / 1000.0 + 0.1;
    let sweep = |from: f64| -> Vec<_> { (0..14).map(|n| run(whole + from + 0.003 * f64::from(n))).collect() };
    let (before, after) = (sweep(-0.045), sweep(0.1));
    let late = |runs: &[(Option<f64>, u64, Option<f64>)]| runs.iter().map(|run| run.1).max();
    assert!(
        late(&before) <= late(&after).map(|most| most + 5),
        "whole at {whole} s. Just before: {before:?}\nAfter: {after:?}"
    );
}
