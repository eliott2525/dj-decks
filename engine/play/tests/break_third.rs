//! A third attack: on the repairs that `break_repairs.rs` asked for. All sounds are made here.
#![cfg(target_os = "linux")]

mod tools;

use std::fs;
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;
use tools::stick::{SONG, Stick};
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

/// The song of the command line lasts 40 s. Another one takes its place while it is read.
#[test]
fn the_report_keeps_the_length_of_a_first_song_that_was_left() {
    let stick = Stick::new(&[("Night", 40), ("Day", 1)]);
    let played = night(&stick, "0 play\n0.2 load day\n1 end\n", &[("STICK_SPEED", 10)]);
    assert_eq!(played.report["track"]["seconds"], 40.0);
}

/// The same script, stick and song. Once the stick is faster.
#[test]
fn two_runs_of_the_same_script_can_be_compared_also_when_the_first_song_was_left() {
    let stick = Stick::new(&[("Night", 20), ("Day", 1)]);
    let reports = [10, 100].map(|speed| {
        let script = "0 play\n0.3 load day\n1 end\n";
        let top = stick.folder.path("stick");
        let song = ["--bpm", "120", "--first", "0", "--stick", &top, "night"];
        let played = live(&stick.folder, "stick/DECKS/MUSIC", script, &[("STICK_SPEED", speed)], &song);
        stick.folder.write(&format!("{speed}.json"), played.report.to_string())
    });
    let done = deck_play(&["compare", &reports[0], &reports[1]]);
    assert_eq!(done.code, Some(0), "{}", done.err);
}

/// The beats of the options are there from the start, and a stick that was pulled out isn't a slow one.
#[test]
fn other_beats_or_a_stick_that_was_pulled_out_are_never_only_a_warning() {
    let stick = Stick::new(&[("Night", 20), ("Day", 1)]);
    let run = |name: &str, bpm: &str, script: &str, speed: &[(&str, u64)]| {
        let top = stick.folder.path("stick");
        let song = ["--bpm", bpm, "--first", "0", "--stick", &top, "night"];
        let played = live(&stick.folder, "stick/DECKS/MUSIC", script, speed, &song);
        stick.folder.write(name, played.report.to_string())
    };
    let left = "0 play\n0.3 load day\n1 end\n";
    let [slow, fast] = ["120", "140"].map(|bpm| run(bpm, bpm, left, &[("STICK_SPEED", 10)]));
    let why = refused(&["compare", &slow, &fast]).err;
    assert!(why.contains("the beats: '"), "{why}");

    let whole = run("whole", "120", "0 play\n1 end\n", &[("STICK_SPEED", 100)]);
    let pulled = run("pulled", "120", "0 play\n1 end\n", &[("STICK_SPEED", 10), ("STICK_GONE", 4_000_000)]);
    let why = refused(&["compare", &whole, &pulled]).err;
    assert!(why.contains("the track: '"), "{why}");
}

/// Both scripts have one round. The time 2.011 s is a little more after it was divided by a billion and multiplied again.
#[test]
fn a_first_song_that_was_left_isnt_read_any_more_however_long_the_script_is() {
    for end in ["2.010", "2.011"] {
        let stick = Stick::new(&[("Night", 40), ("Day", 1)]);
        let script = format!("0 play\n0.2 load day\n{end} end\n");
        let played = night(&stick, &script, &[("STICK_SPEED", 5)]);
        assert!(played.report["loads"][0]["read_ms"].is_null(), "{end}: {}", played.report["loads"][0]);
    }
}

#[test]
fn no_note_says_that_a_song_plays_when_it_cant() {
    let stick = Stick::new(&[("Night", 2), ("Day", 2)]);
    fs::write(stick.file(1), vec![7; 400_000]).unwrap();
    let played = night(&stick, "0 play\n0.3 load day\n1.2 end\n", &[]);
    assert!(played.report["loads"][1]["refused"].is_string());
    let text = played.done.all();
    assert!(!text.contains("plays without beats"), "{text}");
}

/// Another file lies under the name of the second song. Once, the run is over before the script comes to it.
#[test]
fn no_note_says_that_a_song_plays_when_the_run_was_over_first() {
    let stick = Stick::new(&[("Night", 2), ("Day", 2)]);
    let mut file = fs::read(stick.file(1)).unwrap();
    *file.last_mut().unwrap() ^= 1;
    fs::write(stick.file(1), file).unwrap();
    let (top, script) = (stick.folder.path("stick"), stick.folder.write("script.txt", "0 play\n1 load day\n2 end\n"));
    for (seconds, plays) in [("2", true), ("0.5", false)] {
        let options = ["--runs", "1", "--stick", &top, "--script", &script, "--seconds", seconds];
        let (done, report) = report(&stick.folder, "night", &options);
        let load = &report["loads"][1];
        assert!(load["file"] == "changed" && load["on_deck_at"].is_number() == plays, "{seconds}: {load}");
        assert_eq!(done.all().contains("plays without beats"), plays, "{seconds}: {}", done.all());
    }
}

// What holds.

/// The first song comes back in each round, also by its name, and the length and the end of each one stay right.
#[test]
fn a_song_that_comes_back_is_never_the_one_that_was_stopped() {
    let stick = Stick::new(&[("Night", 12), ("Day", 8)]);
    let top = stick.folder.path("stick");
    let script = "0 play\n0.3 load day\n0.9 play\n1.2 load\n1.3 play\n1.6 load night\n2.2 play\n2.5 load night\n3 play\n3.4 end\n";
    for seconds in ["3.39", "3.41", "10"] {
        let options = ["--seconds", seconds, "--stick", &top, "night"];
        let played = live(&stick.folder, "stick/DECKS/MUSIC", script, &[("STICK_SPEED", 8)], &options);
        let long = pieces(&played.sound).into_iter().filter(|piece| piece.frames > u64::from(RATE) / 20);
        let heard: Vec<(u64, bool)> = long.map(|piece| (piece.place / SONG, piece.place % SONG < 2400)).collect();
        let round = [(0, true), (1, true), (1, true), (0, true), (0, true)];
        let rounds = if seconds == "10" { 3 } else { 1 };
        let wanted: Vec<_> = round.iter().copied().cycle().take(heard.len()).collect();
        assert!(heard.len() >= 5 * rounds - 1 && heard == wanted, "{seconds}: {heard:?}\n{:#}", played.report["loads"]);
        assert_eq!(played.report["missing_frames"], 0);
    }
}

/// With `--beats find`, the first song is searched. Another one is on the deck when the answer could come.
#[test]
fn a_first_song_that_was_stopped_never_gives_beats() {
    let stick = Stick::new(&[("Night", 40), ("Day", 1)]);
    let file = stick.file(0);
    let script = format!("0 play\n0.2 load {}\n0.4 play\n3 end\n", stick.file(1));
    let options = ["--beats", "find", file.as_str()];
    let played = live(&stick.folder, "stick/DECKS/MUSIC", &script, &[("STICK_SPEED", 10)], &options);
    assert_eq!(played.report["search"]["came_at"], serde_json::Value::Null);
    assert_eq!(played.report["loads"][1]["beats_at"], serde_json::Value::Null);
}

/// The full stop, and the comma back to the first song while the first one was stopped: it is read again, to its end.
#[test]
fn with_the_keyboard_the_first_song_comes_back_whole() {
    let stick = Stick::new(&[("Night", 6), ("Day", 1)]);
    let (top, json) = (stick.folder.path("stick"), stick.folder.path("keys.json"));
    let line = format!("'{}' keys --to clock --stick '{top}' --json '{json}' night", env!("CARGO_BIN_EXE_deck-play"));
    let mut terminal = Command::new("script")
        .args(["-q", "-e", "-c", &line, "/dev/null"])
        .envs([("TERM", "xterm"), ("SHELL", "/bin/sh"), ("LD_PRELOAD", pretend()), ("STICK_SPEED", "1")])
        .env("STICK_DIR", fs::canonicalize(stick.folder.path("stick/DECKS/MUSIC")).unwrap())
        .stdin(std::process::Stdio::piped())
        .stdout(fs::File::create(stick.folder.path("screen")).unwrap())
        .spawn()
        .unwrap();
    let mut keys = terminal.stdin.take().unwrap();
    for (after, key) in [(1600, "."), (900, ","), (3500, "\x1b")] {
        std::thread::sleep(Duration::from_millis(after));
        std::io::Write::write_all(&mut keys, key.as_bytes()).unwrap();
    }
    assert!(wait(&mut terminal, Duration::from_secs(20)).is_some(), "it doesn't end");
    let report: serde_json::Value = serde_json::from_str(&fs::read_to_string(&json).unwrap()).unwrap();
    let last = &report["loads"][2];
    assert!(last["file"] == "whole" && last["cut"] == false && last["beats_at"].is_number(), "{:#}", report["loads"]);
}
