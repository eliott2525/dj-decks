//! Tries to break the loading of songs: sticks that go at a bad moment, odd files, odd names, and what the report claims.
//! All sounds are made here.
#![cfg(target_os = "linux")]

mod tools;

use deck_bench::tracks::{kicks, places};
use serde_json::{Value, json};
use std::fs;
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;
use tools::stick::{SONG, Stick, sound};
use tools::*;

/// Of a WAV file with 32-bit floats.
const BYTES_PER_SECOND: u64 = RATE as u64 * 8;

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

/// Runs the program with these arguments. The files in `slow` come from a stick that behaves like this.
#[track_caller]
fn run(folder: &Folder, slow: &str, stick: &[(&str, u64)], args: &[&str]) -> Done {
    let mut command = Command::new(env!("CARGO_BIN_EXE_deck-play"));
    command.current_dir(folder.path("")).args(args).env("LD_PRELOAD", pretend());
    command.env("STICK_DIR", fs::canonicalize(folder.path(slow)).unwrap());
    command.envs(stick.iter().map(|(name, value)| (name, value.to_string())));
    let done = finish(&mut command, Input::Closed, Duration::from_secs(40)).expect("it hangs");
    assert!(done.code.is_some() && !done.all().contains("panicked"), "{:?} {}", done.code, done.all());
    done
}

/// Plays a script on the real clock, and gives the sound and the report too.
#[track_caller]
fn live(folder: &Folder, slow: &str, script: &str, stick: &[(&str, u64)], song: &[&str]) -> Played {
    let script = folder.write("script.txt", script);
    let (saved, report) = (folder.path("sound.wav"), folder.path("report.json"));
    let mut args = vec!["run", "--to", "clock", "--priority", "0", "--script", &script, "--save", &saved];
    args.extend(["--json", &report]);
    args.extend(song);
    let done = run(folder, slow, stick, &args);
    assert!(matches!(done.code, Some(0 | 1)), "{:?} {}", done.code, done.all());
    let report = serde_json::from_str(&fs::read_to_string(&report).unwrap()).unwrap();
    let (_, sound) = read_wav(&fs::read(&saved).unwrap());
    Played { done, report, sound }
}

/// The song "Night" of a stick.
#[track_caller]
fn night(stick: &Stick, script: &str, speed: &[(&str, u64)], options: &[&str]) -> Played {
    let top = stick.folder.path("stick");
    let song = [options, &["--stick", &top, "night"]].concat();
    live(&stick.folder, "stick/DECKS/MUSIC", script, speed, &song)
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or_else(|| panic!("{value} is no number"))
}

/// The long pieces: which song, from which second of it, and for how many seconds.
fn heard(played: &Played) -> Vec<(u64, f64, f64)> {
    let seconds = |frames: u64| frames as f64 / f64::from(RATE);
    let long = pieces(&played.sound).into_iter().filter(|piece| piece.frames > u64::from(RATE) / 20);
    long.map(|piece| (piece.place / SONG, seconds(piece.place % SONG), seconds(piece.frames))).collect()
}

// What is on the deck stays there.

#[test]
fn a_stick_that_goes_within_the_first_second_of_the_next_song_doesnt_stop_the_one_that_plays() {
    let stick = Stick::new(&[("Night", 4), ("Day", 20)]);
    // All of Night, then the first 0.68 s of Day and its last piece, which the decoder asks for early. Nothing more comes.
    let gone = 4 * BYTES_PER_SECOND + 300_000;
    let played = night(&stick, "0 play\n0.7 load day\n2 end\n", &[("STICK_SPEED", 20), ("STICK_GONE", gone)], &[]);
    let load = &played.report["loads"][1];
    assert!(load["on_deck_at"].is_null(), "a piece of a second took the place of the song that played: {load}");
    assert!(matches!(heard(&played)[..], [(0, _, lasts)] if lasts > 1.9), "{:?}", heard(&played));
}

#[test]
fn a_stick_that_hangs_while_it_opens_the_next_song_stops_nothing() {
    let stick = Stick::new(&[("Night", 3), ("Day", 20)]);
    let hang = 3 * BYTES_PER_SECOND;
    let played = night(&stick, "0 play\n0.5 load day\n1.5 end\n", &[("STICK_HANG", hang)], &[]);
    assert!(matches!(heard(&played)[..], [(0, _, lasts)] if lasts > 1.4), "{:?}", heard(&played));
}

#[test]
fn files_that_are_no_song_leave_the_deck_alone_and_very_short_songs_play() {
    let folder = Folder::new();
    let night = folder.track("night.wav", RATE, &places(0, 3 * RATE as usize));
    fs::create_dir(folder.path("folder")).unwrap();
    folder.write("empty", "");
    folder.track("nothing.wav", RATE, &[]);
    folder.track("one.wav", RATE, &places(SONG, 1));
    folder.track("short.wav", RATE, &places(2 * SONG, RATE as usize / 2));
    for name in ["folder", "empty", "nothing.wav"] {
        let script = format!("0 play\n0.2 load {name}\n1 end\n");
        let played = live(&folder, "folder", &script, &[], &[&night]);
        assert!(played.report["loads"][1]["refused"].is_string(), "{name}: {}", played.report["loads"]);
        assert!(matches!(heard(&played)[..], [(0, _, lasts)] if lasts > 0.9), "{name}: {:?}", heard(&played));
    }
    let script = "0 play\n0.2 load one.wav\n0.4 play\n0.6 load short.wav\n0.8 play\n1.5 end\n";
    let played = live(&folder, "folder", script, &[], &[&night]);
    let heard = heard(&played);
    assert!(matches!(heard[..], [(0, ..), (2, from, lasts)] if from < 0.05 && lasts > 0.4), "{heard:?}");
}

/// A download that stopped is refused at once. Its thread must not go on reading the stick.
#[test]
fn a_song_that_was_refused_doesnt_slow_the_next_one_down() {
    let folder = Folder::new();
    fs::create_dir(folder.path("slow")).unwrap();
    let night = folder.track("night.wav", RATE, &places(0, 3 * RATE as usize));
    let song = folder.track("slow/day.wav", RATE, &places(SONG, 20 * RATE as usize));
    let mut half = b"\0\0\0\x14ftypM4A \0\0\0\0M4A \x01\0\0\0mdat".to_vec();
    half.resize(16_000_000, 0);
    let day = |others: usize| {
        let mut script = String::from("0 play\n");
        for n in 0..others {
            let file = folder.write(&format!("slow/half{n}.m4a"), &half);
            script += &format!("{:.1} load {file}\n", 0.1 + 0.5 * n as f64);
        }
        script += &format!("1.6 load {song}\n3 end\n");
        let played = live(&folder, "slow", &script, &[("STICK_SPEED", 10)], &[&night]);
        let loads = played.report["loads"].as_array().unwrap();
        assert!(loads[1..=others].iter().all(|load| load["refused"].is_string()), "{loads:?}");
        number(&loads.last().unwrap()["first_sound_ms"])
    };
    let (alone, after) = (day(0), day(3));
    assert!(after < 2.0 * alone + 50.0, "{alone} ms alone, and {after} ms after three files that were refused");
}

/// A song that stays on the deck says why the next one can't be played, and what helps against it.
#[test]
fn a_changed_file_that_cant_be_played_says_that_the_mac_wrote_another_one() {
    let stick = Stick::new(&[("Night", 2), ("Day", 2)]);
    fs::write(stick.file(1), "no music at all").unwrap();
    let played = night(&stick, "0 play\n0.3 load day\n1 end\n", &[], &[]);
    let without = night(&stick, "0 play\n1 end\n", &[], &[]);
    assert!(!without.done.out.contains("repair-files"));
    assert_eq!(played.report["loads"][1]["file"], "changed");
    assert!(played.done.out.contains("repair-files"), "nobody says what the file is: {}", played.done.out);
}

/// Freeing the old song takes longer the longer it was, and it happens on the thread that presses the buttons.
#[test]
fn no_press_is_late_when_a_long_song_leaves_the_deck() {
    let folder = Folder::new();
    let night = folder.track("night.wav", RATE, &places(0, RATE as usize));
    let day = folder.track("day.wav", RATE, &places(SONG, RATE as usize));
    // Fifteen minutes of silence with 16 bits. Only its head is really on the disk.
    let bytes = 900 * RATE * 4;
    let mut head = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x80\xbb\0\0\0\xee\x02\0\x04\0\x10\0data".to_vec();
    head[4..8].copy_from_slice(&(bytes + 36).to_le_bytes());
    head.extend(bytes.to_le_bytes());
    let long = folder.write("long.wav", head);
    fs::File::options().write(true).open(&long).unwrap().set_len(u64::from(bytes) + 44).unwrap();
    let late = |last: &str| {
        let presses: String =
            (0..240).map(|n| format!("{:.4} tempo {}\n", 3.1 + 0.001 * f64::from(n), n % 5)).collect();
        let script = format!("0 play\n0.2 load {long}\n2.8 play\n{presses}{last}3.6 end\n");
        live(&folder, "", &script, &[], &[&night]).report["late"]["presses"].as_u64().unwrap()
    };
    // Other work on the computer can make a press late too, but not three times in a row just when the song leaves.
    let mut tries = Vec::new();
    while tries.len() < 3 {
        let (stays, goes) = (late(""), late(&format!("3.2 load {day}\n")));
        if goes <= stays {
            return;
        }
        tries.push((stays, goes));
    }
    panic!("late presses when the long song stays on the deck, and when it leaves: {tries:?}");
}

#[test]
fn a_hundred_and_twenty_fast_loads_end_with_the_newest_song() {
    let folder = Folder::new();
    let night = folder.track("night.wav", RATE, &places(0, 3 * RATE as usize));
    folder.track("day.wav", RATE, &places(SONG, 2 * RATE as usize));
    folder.track("noon.wav", RATE, &places(2 * SONG, 2 * RATE as usize));
    let mut script = String::from("0 play\n");
    for n in 0..120 {
        script += &format!("{:.3} load {}\n", 0.1 + f64::from(n) * 0.007, ["noon.wav", "day.wav"][n as usize % 2]);
    }
    script += "1.4 play\n2 end\n";
    let played = live(&folder, ".", &script, &[], &[&night]);
    assert!(matches!(heard(&played).last(), Some((1, from, _)) if *from < 0.05), "{:?}", heard(&played));
    assert_eq!(played.report["loads"].as_array().unwrap().len(), 100);
    assert!(played.done.out.contains("121 songs were loaded"), "{}", played.done.out);
}

#[test]
fn a_new_round_never_gets_the_song_that_was_still_on_its_way() {
    let stick = Stick::new(&[("Night", 2), ("Day", 20)]);
    // Day is chosen just before the end of each round, and needs 0.2 s.
    let script = "0 play\n0.95 load day\n1 end\n";
    let played = night(&stick, script, &[("STICK_SPEED", 2)], &["--seconds", "4"]);
    let heard = heard(&played);
    assert!(heard.len() == 4 && heard.iter().all(|(song, from, _)| *song == 0 && *from < 0.05), "{heard:?}");
    let loads = played.report["loads"].as_array().unwrap();
    assert!(loads[1..].iter().all(|load| load["on_deck_at"].is_null()), "{loads:?}");
}

#[test]
fn the_same_song_twice_and_the_first_one_by_its_name_begin_again_with_their_beats() {
    let stick = Stick::new(&[("Night", 5), ("Day", 5)]);
    let script = "0 play\n0.3 load day\n0.6 play\n0.8 load day\n1.1 play\n1.2 jump 4\n1.5 load night\n1.8 play\n\
                  1.9 jump 4\n2.2 end\n";
    let played = night(&stick, script, &[("STICK_SPEED", 100)], &[]);
    let songs: Vec<(u64, bool)> = heard(&played).iter().map(|(song, from, _)| (*song, *from > 1.9)).collect();
    assert_eq!(songs, [(0, false), (1, false), (1, false), (1, true), (0, false), (0, true)], "{:?}", heard(&played));
}

#[test]
fn a_file_without_end_as_the_next_song_doesnt_stop_the_program() {
    // Some file systems let a file say any length, and so does a damaged stick.
    let folder = Folder::new();
    let night = folder.track("night.wav", RATE, &places(0, 3 * RATE as usize));
    let long = format!("/dev/shm/break-loading-{}", std::process::id());
    let made = fs::File::create(&long).and_then(|file| file.set_len(1 << 62));
    let script = format!("0 play\n0.3 load {long}\n1 end\n");
    let done = made.is_ok().then(|| {
        let script = folder.write("script.txt", &script);
        deck_play(&["run", "--to", "clock", "--priority", "0", "--script", &script, &night])
    });
    fs::remove_file(&long).unwrap();
    // Without such a file system, there is nothing to test.
    let Some(done) = done else { return };
    assert!(matches!(done.code, Some(0 | 1)), "it ends with {:?}: {}", done.code, done.err);
}

#[test]
fn a_pipe_as_the_next_song_doesnt_hang_a_run_without_a_clock() {
    let folder = Folder::new();
    let night = folder.track("night.wav", RATE, &places(0, RATE as usize));
    let pipe = folder.path("pipe");
    assert!(Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    let script = folder.write("script.txt", format!("0 play\n0.1 load {pipe}\n0.5 end\n"));
    let mut command = Command::new(env!("CARGO_BIN_EXE_deck-play"));
    command.args(["run", "--script", &script, &night]);
    assert!(finish(&mut command, Input::Closed, Duration::from_secs(8)).is_some(), "it hangs");
}

// Beats.

#[test]
fn a_tempo_from_the_options_never_takes_the_first_beat_of_another_file() {
    let stick = Stick::new(&[("Night", 5)]);
    fs::write(stick.file(0), sound(5 * SONG, 5)).unwrap();
    let played = night(&stick, "0 play\n1 end\n", &[("STICK_SPEED", 50)], &["--bpm", "100"]);
    assert_eq!(played.report["stick"]["file"], "changed");
    assert_eq!(played.report["track"]["grid"]["from"], "options");
    assert_eq!(played.report["track"]["grid"]["bar"], false);
    assert!(played.done.out.contains("isn't what the Mac wrote"), "{}", played.done.out);
}

#[test]
fn beats_that_come_while_another_song_is_on_the_deck_never_reach_that_one() {
    let stick = Stick::new(&[("Night", 20), ("Day", 20)]);
    // Day isn't what the Mac wrote. Night is still being read when Day takes its place.
    fs::write(stick.file(1), sound(5 * SONG, 20)).unwrap();
    let script = "0 play\n0.1 load day\n1 play\n2.5 jump 4\n3 end\n";
    let played = night(&stick, script, &[("STICK_SPEED", 10)], &[]);
    let heard = heard(&played);
    assert!(matches!(heard[..], [(0, ..), (5, from, lasts)] if from < 0.05 && lasts > 1.9), "{heard:?}");
}

/// Loads, plays and jumps at random moments, from sticks with several speeds. The second song isn't what the Mac wrote,
/// and the third is no music.
#[test]
fn whatever_is_pressed_only_the_right_file_ever_jumps_by_its_beats() {
    std::thread::scope(|runs| {
        for seed in 1..=8_u64 {
            runs.spawn(move || {
                let stick = Stick::new(&[("Night", 6), ("Day", 6), ("Noon", 6), ("Dawn", 6)]);
                fs::write(stick.file(1), sound(5 * SONG, 6)).unwrap();
                fs::write(stick.file(2), vec![7; 2_304_044]).unwrap();
                let mut random = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                let mut next = |most: u64| {
                    random ^= random << 13;
                    random ^= random >> 7;
                    random ^= random << 17;
                    random % most
                };
                let mut script = String::from("0 play\n1.6 end\n");
                for _ in 0..30 {
                    let what = ["load day", "load noon", "load dawn", "load", "play", "jump 1", "jump 4", "load night"];
                    script += &format!("{:.3} {}\n", 0.05 + next(1500) as f64 / 1000.0, what[next(8) as usize]);
                }
                let speed = [5, 20, 100][next(3) as usize];
                let played = night(&stick, &script, &[("STICK_SPEED", speed)], &["--seconds", "3.2"]);
                let heard = heard(&played);
                for pair in heard.windows(2) {
                    let ((song, from, lasts), (then, place, _)) = (pair[0], pair[1]);
                    // After a pause it goes on where it was, and after a load at its beginning.
                    let jumped = song == 5 && then == 5 && place > 0.05 && (place - from - lasts).abs() > 0.05;
                    assert!(!jumped, "seed {seed} at {speed} MB/s: {heard:?}\n{script}");
                }
                let loads = played.report["loads"].as_array().unwrap();
                let changed = loads.iter().filter(|load| load["file"] == "changed");
                assert!(changed.clone().all(|load| load["beats_at"].is_null()), "seed {seed}: {loads:?}");
            });
        }
    });
}

/// The README: "when the deck got its beats. null when it got none".
#[test]
fn the_report_says_that_a_song_got_its_beats_only_when_it_was_still_on_the_deck() {
    let stick = Stick::new(&[("Night", 20), ("Day", 20)]);
    let played = night(&stick, "0 play\n0.1 load day\n1 play\n3 end\n", &[("STICK_SPEED", 10)], &[]);
    let (first, second) = (&played.report["loads"][0], &played.report["loads"][1]);
    let off = number(&second["on_deck_at"]);
    assert!(first["beats_at"].as_f64().is_none_or(|at| at < off), "off the deck at {off} s, beats at {first}");
}

/// Forty seconds with a kick on each beat, 125 in a minute.
fn raw(folder: &Folder) -> String {
    let beats: Vec<f64> = (0..83).map(|beat| f64::from(14_400 + beat * 23_040)).collect();
    folder.track("raw.wav", RATE, &kicks(RATE, 40 * RATE as usize, &beats))
}

#[test]
fn the_report_says_that_the_found_beats_came_only_when_their_song_was_on_the_deck() {
    let folder = Folder::new();
    let day = folder.track("day.wav", RATE, &places(SONG, 3 * RATE as usize));
    let script = folder.write("script.txt", format!("0 play\n0.5 load {day}\n0.6 play\n2 end\n"));
    // Day is on the deck from 0.5 s on, to the end.
    let (_, report) = report(&folder, &raw(&folder), &["--script", &script, "--beats", "find:1"]);
    assert_eq!((&report["search"]["came_at"], &report["loads"][0]["beats_at"]), (&json!(null), &json!(null)));
}

#[test]
fn the_found_beats_are_those_of_the_first_song_also_when_another_one_is_on_the_deck() {
    let folder = Folder::new();
    let raw = raw(&folder);
    folder.track("day.wav", RATE, &places(SONG, 20 * RATE as usize));
    // The search ends while Day plays, and Day has no beats. In the second round, the first song has them.
    let script = "0 play\n0.1 load day.wav\n0.4 play\n5.5 jump 4\n6 end\n";
    let played = live(&folder, ".", script, &[], &["--beats", "find", "--seconds", "8", &raw]);
    let day: Vec<_> = heard(&played).into_iter().filter(|(song, ..)| *song == 1).collect();
    assert!(matches!(day[..], [(1, a, lasts), (1, b, _)] if a < 0.05 && lasts > 5.0 && b < 0.05), "{day:?}");
    assert_eq!(played.report["search"]["answer"], "sure", "{}", played.report["search"]);
    assert_eq!(played.report["track"]["grid"]["from"], "player");
}

#[test]
fn a_run_without_a_clock_says_which_songs_were_on_the_deck() {
    let folder = Folder::new();
    let night = folder.track("night.wav", RATE, &places(0, RATE as usize));
    let day = folder.track("day.wav", RATE, &places(SONG, RATE as usize));
    folder.write("day.wav.beats.txt", "bpm 120\nfirst 0\n");
    let played = play(&folder, &night, &format!("0 play\n0.2 load {day}\n0.3 play\n0.9 end\n"), &[]);
    assert_eq!(heard(&played).len(), 2);
    let load = &played.report["loads"][1];
    assert!(load["on_deck_at"].is_number(), "'null when it never did', and it did: {load}");
}

// Names, and files that must stay as they are.

#[test]
fn compare_notices_that_a_script_loaded_another_song_under_the_same_name() {
    let folder = Folder::new();
    let night = folder.track("night.wav", RATE, &places(0, RATE as usize));
    let day = folder.path("day.wav");
    let script = folder.write("script.txt", format!("0 play\n0.2 load {day}\n0.3 play\n0.9 end\n"));
    let reports = [SONG, 2 * SONG].map(|from| {
        folder.track("day.wav", RATE, &places(from, RATE as usize));
        let json = folder.path(&format!("{from}.json"));
        assert!(matches!(deck_play(&["run", "--script", &script, "--json", &json, &night]).code, Some(0 | 1)));
        json
    });
    let done = deck_play(&["compare", &reports[0], &reports[1]]);
    assert!(done.code == Some(2) || done.all().contains("Warning: not the same"), "{}", done.all());
}

#[test]
fn a_script_loads_a_file_whatever_its_name_is() {
    let folder = Folder::new();
    let night = folder.track("night.wav", RATE, &places(0, RATE as usize));
    for name in ["day (1), it's fine.wav", "Été.wav", "day #1.wav", "two  spaces.wav"] {
        let day = folder.track(name, RATE, &places(SONG, RATE as usize));
        let script = folder.write("script.txt", format!("0 play\n0.2 load {day}\n0.9 end\n"));
        let done = deck_play(&["run", "--script", &script, &night]);
        // It may also say what is wrong with the name before it starts.
        assert!(done.code == Some(2) || !done.out.contains("can't be played"), "'{name}': {}", done.out);
    }
}

#[test]
fn load_never_writes_onto_a_stick() {
    let stick = Stick::new(&[("Night", 1)]);
    let (top, to) = (stick.folder.path("stick"), stick.folder.path("stick/DECKS/report.json"));
    let done = deck_play(&["load", "--stick", &top, "--json", &to, "night"]);
    assert!(!exists(&to), "a new file in the folder of the Mac: {}", done.all());
}

#[test]
fn load_never_writes_over_a_song_that_it_loads() {
    let folder = Folder::new();
    let music = wav(RATE, 2, places(0, RATE as usize).as_flattened());
    // The content decides what is music, and not the name.
    let song = folder.write("song.json", &music);
    deck_play(&["load", "--json", &song, &song]);
    let first = fs::read(&song).unwrap() == music;
    // The same file with a second name.
    let (day, link) = (folder.write("day.wav", &music), folder.path("report.json"));
    std::os::unix::fs::symlink(&day, &link).unwrap();
    deck_play(&["load", "--json", &link, &day]);
    let second = fs::read(&day).unwrap() == music;
    assert_eq!((first, second), (true, true), "whether the two songs are still there");
}

#[test]
fn the_report_of_load_never_holds_a_part_of_the_name() {
    let folder = Folder::new();
    let song = folder.track("Mr. Nobody - Secret Night", RATE, &places(0, RATE as usize));
    let done = deck_play(&["load", "--json", "-", &song]);
    assert!(!done.out.to_lowercase().contains("secret"), "{}", done.out);
}

#[test]
fn load_measures_the_other_songs_also_when_one_is_missing() {
    let stick = Stick::new(&[("Night", 1), ("Day", 1), ("Noon", 1)]);
    fs::remove_file(stick.file(0)).unwrap();
    for cold in [&[][..], &["--cold"]] {
        let done = deck_play(&[&["load"], cold, &["--json", "-", "--stick", &stick.folder.path("stick")]].concat());
        assert_eq!(done.code, Some(1), "{cold:?}: {}", done.all());
        let report: Value = serde_json::from_str(&done.out).expect("a report");
        assert_eq!(report["loads"].as_array().unwrap().len(), 3, "{cold:?}");
    }
}
