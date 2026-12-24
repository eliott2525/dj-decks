//! Wrong options, commands and files: the program says what is wrong and ends with 2. It never panics and never hangs.

mod tools;

use deck_bench::tracks::places;
use tools::*;

/// A command that would work, with these options in it.
fn run<'a>(options: &[&'a str]) -> Vec<&'a str> {
    [&["run"], options, &["made-up:1"]].concat()
}

/// Every value is refused, and so is the option without a value.
fn refuses(option: &str, values: &[&str]) {
    for value in values {
        refused(&run(&["--seconds", "0.1", option, value]));
    }
    refused(&["run", "made-up:1", option]);
}

/// The values at the limits work.
fn takes(option: &str, values: &[&str]) {
    let folder = Folder::new();
    let script = folder.write("script.txt", "0.05 play\n0.2 end\n");
    for value in values {
        let report = report(&folder, "made-up:1", &["--script", &script, option, value]).1;
        assert!(report["sound"]["frames"].as_u64().unwrap() > 0, "{option} {value}");
    }
}

const NOT_NUMBERS: [&str; 5] = ["nan", "inf", "-inf", "many", ""];

#[test]
fn to_takes_only_the_places_there_are() {
    refuses("--to", &["radio", "", "Nowhere else", "1"]);
}

#[cfg(not(feature = "card"))]
#[test]
fn a_card_that_was_not_built_in_is_refused() {
    refused(&run(&["--to", "card"]));
}

#[test]
fn rate_takes_8000_to_192000() {
    refuses("--rate", &NOT_NUMBERS);
    refuses("--rate", &["0", "-48000", "7999", "192001", "99999999999999999999"]);
    takes("--rate", &["8000", "192000"]);
}

#[test]
fn block_takes_1_to_8192() {
    refuses("--block", &NOT_NUMBERS);
    refuses("--block", &["0", "-1", "8193", "99999999999999999999"]);
    takes("--block", &["1", "8192"]);
}

#[test]
fn runs_takes_1_to_100() {
    refuses("--runs", &NOT_NUMBERS);
    refuses("--runs", &["0", "-1", "101", "99999999999999999999"]);
    takes("--runs", &["1", "100"]);
}

#[test]
fn seconds_takes_a_time_that_can_be_played() {
    refuses("--seconds", &NOT_NUMBERS);
    refuses("--seconds", &["0", "-1", "1e300"]);
}

#[test]
fn beats_must_be_numbers() {
    for value in ["nan", "inf", "many", "", "0", "-120", "1e300"] {
        refused(&run(&["--seconds", "0.1", "--bpm", value, "--first", "0"]));
    }
    for value in ["nan", "inf", "later", "", "1e300"] {
        refused(&run(&["--seconds", "0.1", "--bpm", "120", "--first", value]));
    }
    refused(&["run", "made-up:1", "--bpm"]);
    refused(&["run", "made-up:1", "--bpm", "120", "--first"]);
}

#[test]
fn busy_takes_0_to_64() {
    refuses("--busy", &NOT_NUMBERS);
    refuses("--busy", &["-1", "65", "99999999999999999999"]);
    takes("--busy", &["0", "1"]);
}

#[test]
fn priority_takes_0_to_95() {
    refuses("--priority", &NOT_NUMBERS);
    refuses("--priority", &["-1", "96", "99999999999999999999"]);
    // Linux may say no to a priority, and that is no error.
    takes("--priority", &["0", "1"]);
}

#[test]
fn a_script_must_exist() {
    refuses("--script", &["", "dance", "/nowhere/script.txt"]);
}

#[test]
fn a_file_that_can_not_be_written_is_refused() {
    let folder = Folder::new();
    for option in ["--save", "--json"] {
        // A folder that isn't there, and a folder instead of a file.
        refuses(option, &[&folder.path("missing/file"), &folder.path("")]);
    }
}

#[test]
fn an_option_or_a_command_that_nobody_knows_is_refused() {
    refused(&run(&["--loud"]));
    refused(&run(&["--loud", "3"]));
    refused(&run(&["-x"]));
    refused(&["dance"]);
    refused(&["dance", "made-up:1"]);
    refused(&["--seconds"]);
}

#[test]
fn a_command_without_its_track_is_refused() {
    refused(&["run"]);
    refused(&["run", "--seconds", "0.1"]);
    refused(&["run", "--seconds", "0.1", "made-up:1", "made-up:1"]);
    refused(&["keys"]);
}

#[test]
fn a_length_that_is_none_is_refused() {
    for length in ["-1", "nan", "inf", "long", "", "1e300"] {
        refused(&["run", "--seconds", "0.1", &format!("made-up:{length}")]);
    }
}

#[test]
fn without_any_word_it_says_something() {
    for args in [&[][..], &["--help"], &["cards"]] {
        let done = deck_play(args);
        assert!(!done.all().trim().is_empty(), "{args:?} says nothing");
    }
}

#[test]
fn a_file_that_is_no_music_is_refused() {
    let folder = Folder::new();
    let sound = wav(RATE, 2, places(0, 4_800).as_flattened());
    for track in [
        folder.path("missing.wav"),
        folder.path(""),
        folder.write("empty.wav", ""),
        folder.write("text.mp3", "This is a letter, and not a song.\n".repeat(200)),
        folder.write("header.wav", &sound[..30]),
        folder.write("no-sound.wav", wav(RATE, 2, &[])),
        folder.write("zeros.flac", vec![0u8; 5_000]),
    ] {
        refused(&["run", "--seconds", "0.1", "--bpm", "120", "--first", "0", &track]);
    }
}

#[test]
fn a_file_with_a_wrong_name_is_still_music() {
    let folder = Folder::new();
    let track = folder.write("wrong.mp3", wav(RATE, 2, places(0, 24_000).as_flattened()));
    let played = play(&folder, &track, "0 key-lock off\n0.1 play\n0.4 end\n", &[]);
    assert_eq!(pieces(&played.sound).len(), 1);
}

#[test]
fn a_track_without_beats_never_panics() {
    let folder = Folder::new();
    let track = folder.track("track.wav", RATE, &places(0, 24_000));
    let script = folder.write("script.txt", "0.1 play\n0.2 loop 1\n0.3 jump 1\n0.4 end\n");
    // The README doesn't say whether it plays without them. If it doesn't, it says so.
    let done = deck_play(&["run", "--script", &script, "--runs", "1", &track]);
    assert!(done.code != Some(2) || !done.err.trim().is_empty());
    // A beats file that is wrong is somebody's mistake, and must not be passed over in silence.
    folder.write("track.wav.beats.txt", "bpm fast\nfirst 0\n");
    let done = deck_play(&["run", "--script", &script, "--runs", "1", &track]);
    assert!(done.code == Some(2) || !done.err.trim().is_empty(), "{}", done.all());
}
