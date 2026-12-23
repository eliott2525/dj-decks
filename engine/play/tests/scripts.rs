//! The language of the scripts, and the scripts that are built in.

mod tools;

use deck_bench::tracks::places;
use tools::*;

/// The names in the README.
const BUILT_IN: [&str; 6] = ["everything", "plain", "key-lock", "tiny-loops", "scratch", "jumps"];

fn placed(folder: &Folder) -> String {
    folder.track("placed.wav", RATE, &places(0, 6 * RATE as usize))
}

/// Checks which scripts sound the same as the first one.
fn compare(scripts: &[(&str, bool)]) {
    let folder = Folder::new();
    let track = placed(&folder);
    let first = play(&folder, &track, scripts[0].0, &[]);
    for (script, same) in &scripts[1..] {
        let other = play(&folder, &track, script, &[]);
        assert_eq!(other.hash() == first.hash(), *same, "{script:?} next to {:?}", scripts[0].0);
        assert_eq!(other.sound == first.sound, *same, "the hash and the saved sound disagree: {script:?}");
    }
}

fn seconds(script: &str, options: &[&str]) -> f64 {
    let folder = Folder::new();
    let played = play(&folder, "made-up:2", script, options);
    played.sound.len() as f64 / f64::from(RATE)
}

/// To one block, because the last one may be whole.
fn assert_seconds(found: f64, expected: f64) {
    assert!((found - expected).abs() <= BLOCK as f64 / f64::from(RATE) + 1e-9, "{found} s instead of {expected}");
}

#[test]
fn comments_empty_lines_and_the_order_of_the_lines_change_nothing() {
    compare(&[
        ("0.1 play\n0.3 jump 1\n0.5 tempo 5\n0.8 end\n", true),
        ("# First a comment.\n\n0.1 play # and one here\n\n0.3 jump 1\n#0.4 jump 1\n0.5 tempo 5\n0.8 end\n", true),
        ("0.8 end\n0.5 tempo 5\n0.1 play\n0.3 jump 1\n", true),
        ("0.1 play\n0.3 jump 1\n0.5 tempo 5\n0.8 end", true),
        ("0.1 play\n0.3 jump 1\n0.8 end\n", false),
    ]);
}

#[test]
fn a_script_can_come_from_the_input() {
    let folder = Folder::new();
    let track = placed(&folder);
    let script = "0.1 play\n0.3 jump 2\n0.6 end\n";
    let saved = folder.path("saved.wav");
    let options = ["--script", "-", "--bpm", "120", "--first", "0", "--runs", "1", "--save", &saved];
    let done = deck_play_with(&[&["run"], &options[..], &[&track]].concat(), Input::Text(script.into()));
    assert!(matches!(done.code, Some(0 | 1)), "{}", done.err);
    let (_, sound) = read_wav(&std::fs::read(&saved).unwrap());
    assert!(sound == play(&folder, &track, script, &[]).sound);
}

#[test]
fn two_actions_at_the_same_time_happen_in_the_order_of_the_lines() {
    // Of two moves at one moment the last one counts (rule 40).
    compare(&[
        ("0 key-lock off\n0.1 play\n0.3 tempo 4\n0.3 tempo 9\n0.6 end\n", true),
        ("0 key-lock off\n0.1 play\n0.3 tempo 9\n0.6 end\n", true),
        ("0 key-lock off\n0.1 play\n0.6 end\n0.3 tempo 4\n0.3 tempo 9\n", true),
        ("0 key-lock off\n0.1 play\n0.3 tempo 9\n0.3 tempo 4\n0.6 end\n", false),
    ]);
}

#[test]
fn a_size_can_be_a_fraction() {
    compare(&[
        ("0.1 play\n0.3 loop 1/32\n0.5 end\n", true),
        ("0.1 play\n0.3 loop 0.03125\n0.5 end\n", true),
        ("0.1 play\n0.3 loop 1/16\n0.5 end\n", false),
    ]);
    compare(&[
        ("0.1 play\n0.6 jump -1/2\n0.9 end\n", true),
        ("0.1 play\n0.6 jump -0.5\n0.9 end\n", true),
        ("0.1 play\n0.6 jump 1/2\n0.9 end\n", false),
    ]);
}

#[test]
fn the_deck_starts_with_quantize_and_key_lock_on_and_slip_off() {
    // The loop isn't pressed on a beat, so quantize is heard.
    let script = |switch: &str| format!("{switch}\n0 tempo 6\n0.1 play\n0.45 loop 1/2\n1.2 loop-exit\n1.6 end\n");
    let all = ["", "0 quantize on", "0 key-lock on", "0 slip off", "0 quantize off", "0 key-lock off", "0 slip on"];
    let scripts = all.map(script);
    let same = |at: usize| at < 4;
    let list: Vec<(&str, bool)> = scripts.iter().enumerate().map(|(at, script)| (script.as_str(), same(at))).collect();
    compare(&list);
}

#[test]
fn a_value_outside_the_limits_is_refused_or_counts_as_the_engine_says() {
    let folder = Folder::new();
    let track = placed(&folder);
    // The README gives the limits of tempo, and the spec those of the others (rules 40, 71 and 83). It leaves open
    // whether the line is wrong, or whether the engine decides.
    for (action, instead) in [
        ("tempo 17", "tempo 16"),
        ("tempo -1000", "tempo -16"),
        ("bend 90", "bend 16"),
        ("loop 65", ""),
        ("loop 0", ""),
        ("loop -1", ""),
        ("loop 1/64", ""),
        ("jump 0", ""),
        ("jump 1000", ""),
    ] {
        let script = |action: &str| {
            let line = if action.is_empty() { String::new() } else { format!("0.3 {action}\n") };
            format!("0 key-lock off\n0.1 play\n{line}0.6 end\n")
        };
        let file = folder.write("limit.txt", script(action));
        let options = ["run", "--script", &file, "--bpm", "120", "--first", "0", "--runs", "1", &track];
        let done = deck_play(&options);
        if done.code == Some(2) {
            assert!(!done.err.trim().is_empty(), "{action} without a message");
        } else {
            let (found, other) = (script(action), script(instead));
            let same = play(&folder, &track, &found, &[]).hash() == play(&folder, &track, &other, &[]).hash();
            assert!(same, "{action} must sound like {instead:?}");
        }
    }
}

#[test]
fn a_script_is_as_long_as_its_end_says() {
    assert_seconds(seconds("0.1 play\n0.7 end\n", &[]), 0.7);
}

#[test]
fn without_an_end_a_script_goes_on_for_a_second_after_its_last_action_has_finished() {
    assert_seconds(seconds("0.4 play\n0.1 tempo 3\n", &[]), 1.4);
    // A hand takes its time.
    assert_seconds(seconds("0.2 scratch 0.5 50 2\n0.3 play\n", &[]), 1.7);
    assert_seconds(seconds("0.1 play\n0.2 edge 0.4 20 2\n", &[]), 1.6);
}

#[test]
fn seconds_cuts_a_script_that_is_longer() {
    let folder = Folder::new();
    let track = placed(&folder);
    let script = "0.1 play\n0.4 jump 1\n1 end\n";
    let whole = play(&folder, &track, script, &[]).sound;
    let cut = play(&folder, &track, script, &["--seconds", "0.6"]).sound;
    assert_seconds(cut.len() as f64 / f64::from(RATE), 0.6);
    assert!(cut[..] == whole[..cut.len()]);
}

#[test]
fn a_script_that_starts_again_gives_the_same_round() {
    let folder = Folder::new();
    // Everything that could stay from one round to the next. It ends in silence, and each round is 60 whole blocks.
    let script = "0.05 play\n0.1 quantize off\n0.15 loop 1/4\n0.2 key-lock off\n0.22 slip on\n0.25 tempo 7\n0.35 play\n\
                  0.4 cue-down\n0.42 cue-up\n0.6 end\n";
    let options = ["--seconds", "1.8", "--block", "480"];
    let sound = play(&folder, &placed(&folder), script, &options).sound;
    let round = frame(0.6) as usize;
    assert_eq!(sound.len(), 3 * round);
    assert!(!silent(&sound[..round]));
    for (number, other) in sound.chunks(round).enumerate().skip(1) {
        let differs = other.iter().zip(&sound).position(|(a, b)| a != b);
        assert_eq!(differs, None, "the first frame of round {number} that isn't like in the first round");
    }
}

#[test]
fn a_bad_line_is_refused_with_its_number() {
    let folder = Folder::new();
    for line in [
        "0.5 dance",
        "0.5",
        "play",
        "play 0.5",
        "abc play",
        "-1 play",
        "nan play",
        "inf play",
        "0.5 tempo",
        "0.5 tempo fast",
        "0.5 tempo nan",
        "0.5 bend",
        "0.5 bend inf",
        "0.5 loop",
        "0.5 loop big",
        "0.5 loop 1/0",
        "0.5 loop 1/",
        "0.5 loop nan",
        "0.5 jump",
        "0.5 jump far",
        "0.5 jump 1/x",
        "0.5 quantize",
        "0.5 quantize maybe",
        "0.5 key-lock 1.5",
        "0.5 slip",
        "0.5 section",
        "0.5 scratch",
        "0.5 scratch 2 50",
        "0.5 scratch 2 50 often",
        "0.5 scratch -2 50 2",
        "0.5 scratch nan 50 2",
        "0.5 edge 2",
        "0.5 edge 2 inf 2",
    ] {
        // Comments and empty lines count too, as in an editor.
        let script = format!("# A comment.\n\n0.1 play\n{}{line}\n0.9 end\n", "\n".repeat(13));
        let path = folder.write("bad.txt", script);
        let done = refused(&["run", "--script", &path, "--runs", "1", "made-up:1"]);
        let message = folder.without(&done.err);
        let numbers: Vec<&str> = message.split(|c: char| !c.is_ascii_digit()).collect();
        assert!(numbers.contains(&"17"), "{line:?} is line 17. The message was: {message}");
    }
}

#[test]
fn a_script_that_is_not_one_never_panics_or_hangs() {
    let folder = Folder::new();
    // Nothing says how long a script without an action is, so only a clear end counts.
    for text in ["", "# Only a comment.\n", "0 end\n"] {
        let path = folder.write("empty.txt", text);
        let done = deck_play(&["run", "--script", &path, "--runs", "1", "made-up:1"]);
        assert!(!done.all().trim().is_empty(), "{text:?} without a word");
    }
    for bytes in [&b"\xff\xfe\x00\x01 play\n"[..], b"RIFF\x00\x00", b"1e300 play\n", b"0 scratch 1e300 50 2\n"] {
        let path = folder.write("bytes.txt", bytes);
        refused(&["run", "--script", &path, "--runs", "1", "made-up:1"]);
    }
    refused(&["run", "--script", &folder.path(""), "--runs", "1", "made-up:1"]);
    refused(&["run", "--script", &folder.path("nowhere.txt"), "--runs", "1", "made-up:1"]);
}

#[test]
fn the_list_names_every_built_in_script() {
    let done = deck_play(&["scripts"]);
    assert_eq!(done.code, Some(0), "{}", done.err);
    for name in BUILT_IN {
        assert!(done.out.contains(name), "{name} isn't in the list:\n{}", done.out);
    }
}

#[test]
fn a_script_that_is_not_built_in_can_not_be_printed() {
    refused(&["scripts", "dance"]);
}

/// The length that a printed script gives itself.
fn end_of(script: &str) -> Option<f64> {
    let lines = script.lines().map(|line| line.split('#').next().unwrap_or(""));
    lines.filter_map(|line| line.trim().strip_suffix("end")?.trim().parse().ok()).next()
}

fn printed_sounds_the_same(name: &str) {
    let folder = Folder::new();
    let printed = deck_play(&["scripts", name]);
    assert_eq!(printed.code, Some(0), "{}", printed.err);
    let file = folder.write("printed.txt", &printed.out);
    // `plain` is for 30 minutes. The others are played to their end.
    let long = end_of(&printed.out).is_some_and(|end| end > 150.0);
    let options: &[&str] = if long || name == "plain" { &["--runs", "1", "--seconds", "20"] } else { &["--runs", "1"] };
    let with = |script: &str| report(&folder, "made-up:60", &[&["--script", script], options].concat()).1;
    let (by_name, by_file) = (with(name), with(&file));
    assert_eq!(hash(&by_name), hash(&by_file), "{name}");
    assert_eq!(by_name["sound"]["frames"], by_file["sound"]["frames"], "{name}");
    assert_eq!(by_name["script"], *name);
    assert_eq!(by_name["memory"]["allocations"], 0, "{name}");
    assert_eq!(by_name["missing_frames"], 0, "{name}");
}

#[test]
fn everything_sounds_the_same_when_it_is_printed_and_played_from_a_file() {
    printed_sounds_the_same("everything");
}

#[test]
fn plain_sounds_the_same_when_it_is_printed_and_played_from_a_file() {
    printed_sounds_the_same("plain");
}

#[test]
fn key_lock_sounds_the_same_when_it_is_printed_and_played_from_a_file() {
    printed_sounds_the_same("key-lock");
}

#[test]
fn tiny_loops_sounds_the_same_when_it_is_printed_and_played_from_a_file() {
    printed_sounds_the_same("tiny-loops");
}

#[test]
fn scratch_sounds_the_same_when_it_is_printed_and_played_from_a_file() {
    printed_sounds_the_same("scratch");
}

#[test]
fn jumps_sounds_the_same_when_it_is_printed_and_played_from_a_file() {
    printed_sounds_the_same("jumps");
}

#[test]
fn the_built_in_scripts_differ_from_each_other() {
    let folder = Folder::new();
    let texts = BUILT_IN.map(|name| deck_play(&["scripts", name]).out);
    let options = |name| ["--runs", "1", "--seconds", "6", "--script", name];
    let hashes = ["plain", "jumps"].map(|name| hash(&report(&folder, "made-up:10", &options(name)).1).to_string());
    assert_ne!(hashes[0], hashes[1]);
    for (at, text) in texts.iter().enumerate() {
        assert!(!texts[..at].contains(text), "{} is printed like another one", BUILT_IN[at]);
    }
}
