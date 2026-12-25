//! `--beats find`: a track that nobody has prepared gets its beats while it plays. With `--to nowhere`, the deck gets them
//! at the exact time that the option says, so these tests give the same sound each time. The songs of a stick are in
//! `stick.rs`, the keyboard is in `keys.rs`, and the answers that come too late are in `src/search.rs`.

mod tools;

use deck_bench::tracks::{kicks, places};
use deck_core::Frame;
use serde_json::{Value, json};
use std::fs;
use tools::*;

/// A beat at 125 per minute, and the first one: 0.48 s and 0.3 s.
const GAP: u64 = 23_040;
const FIRST: u64 = 14_400;
/// The blend at the jump of a loop is over at the jump (rule 31).
const BLEND: u64 = 480;
/// Nobody hears a grid that is this far off: 5 ms. The finder's own tests have the same limit.
const NEAR: i64 = 240;

/// Kicks at these frames. Between them, each frame says which one it is, about 97 dB under full volume and the other way
/// round on the right side. So the finder doesn't hear it, and we know which frame of the track sounds.
fn counted(seconds: u64, at: &[f64]) -> Vec<Frame> {
    let mut track = kicks(RATE, (seconds * u64::from(RATE)) as usize, at);
    for (number, frame) in track.iter_mut().enumerate() {
        if *frame == [0.0; 2] {
            let count = (number + 1) as f32 * STEP;
            *frame = [count, -count];
        }
    }
    track
}

/// 2^-40. A 32-bit float keeps 24 bits, so a track can have 5 minutes.
const STEP: f32 = 1.0 / (1_u64 << 40) as f32;

fn number(frame: Frame) -> Option<u64> {
    let count = frame[0] / STEP;
    (frame[1] == -frame[0] && count >= 1.0 && count.fract() == 0.0).then(|| count as u64 - 1)
}

/// The pieces that play the track straight on, without those that are only the edge of a blend.
fn counts(sound: &[Frame]) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    for (at, frame) in sound.iter().enumerate() {
        let Some(place) = number(*frame) else { continue };
        let at = at as u64;
        match pieces.last_mut() {
            Some(last) if last.end() == at && last.place + last.frames == place => last.frames += 1,
            _ => pieces.push(Piece { at, place, frames: 1 }),
        }
    }
    pieces.retain(|piece| piece.frames >= 100);
    pieces
}

fn beats(count: u64) -> Vec<f64> {
    (0..count).map(|beat| (FIRST + beat * GAP) as f64).collect()
}

/// 60 seconds with a kick on each beat.
fn steady(folder: &Folder) -> String {
    folder.track("steady.wav", RATE, &counted(60, &beats(125)))
}

/// Plays once, without any word about the beats, except in `options`.
fn run(folder: &Folder, track: &str, script: &str, options: &[&str]) -> Played {
    let (script, saved) = (folder.write("script.txt", script), folder.path("saved.wav"));
    let mut args = vec!["--script", &script, "--save", &saved];
    args.extend(options);
    if !options.contains(&"--to") && !options.contains(&"--runs") {
        args.extend(["--runs", "1"]);
    }
    let (done, report) = report(folder, track, &args);
    assert_eq!((&report["memory"]["allocations"], &report["sound"]["broken"]), (&json!(0), &json!(0)));
    let (_, sound) = read_wav(&fs::read(&saved).unwrap());
    Played { done, report, sound }
}

fn answer(played: &Played) -> &str {
    played.report["search"]["answer"].as_str().expect("an answer")
}

fn grid(played: &Played) -> &Value {
    &played.report["track"]["grid"]
}

/// How far a frame of the track is from the nearest kick.
fn off(place: u64) -> i64 {
    let off = (place as i64 - FIRST as i64).rem_euclid(GAP as i64);
    off.min(GAP as i64 - off)
}

#[test]
fn a_loop_and_a_jump_are_on_the_true_beats_once_these_have_come() {
    let folder = Folder::new();
    let track = steady(&folder);
    // The same presses before and after the beats come, at 2.5 s.
    let script =
        "0 key-lock off\n0.1 play\n0.7 loop 4\n1.9 jump 4\n4.1 loop 4\n8.6 loop-exit\n10 jump 4\n12 jump -8\n14 end\n";
    let played = run(&folder, &track, script, &["--beats", "find:2.5"]);
    assert_eq!((answer(&played), &played.report["search"]["came_at"]), ("sure", &json!(2.5)));
    let found = grid(&played);
    assert_eq!((&found["from"], &found["bar"], &found["doubts"]), (&json!("player"), &json!(false), &json!(["bar"])));
    assert!((found["bpm"].as_f64().unwrap() - 125.0).abs() < 0.002, "{found}");
    assert!(played.done.all().contains("The beats came 2.5 s after the start: 125.00 BPM"), "{}", played.done.all());

    let found = counts(&played.sound);
    let turns: Vec<(Piece, i64)> =
        found.windows(2).map(|pair| (pair[0], pair[1].ahead() - pair[0].ahead())).filter(|(_, by)| *by != 0).collect();
    // Loops of 4 beats from the press at 4.1 s until the exit, and then the two jumps. Nothing before that.
    let gap = GAP as i64;
    let ways: Vec<i64> = turns.iter().map(|(_, by)| (*by as f64 / gap as f64).round() as i64).collect();
    assert_eq!(ways, [-4, -4, 4, -8], "{turns:?}");
    for ((last, by), way) in turns.iter().zip(ways) {
        assert!((by - way * gap).abs() <= 1, "{by} frames instead of {way} beats");
        println!("{way} beats: {} frames off", by - way * gap);
        if way == -4 {
            // The last whole frame is where the blend begins.
            let end = last.place + last.frames + BLEND;
            println!("a loop ends {} frames beside the kick", off(end));
            assert!(off(end) <= NEAR, "a loop ends at frame {end}, {} beside the kick", off(end));
        }
    }
    assert!(turns[0].0.end() > frame(4.1), "a loop goes back before anybody knew the beats: {turns:?}");
}

/// The search never holds the sound up, and never changes it.
#[test]
fn until_a_press_uses_them_the_new_beats_change_nothing_that_is_heard() {
    let folder = Folder::new();
    let track = steady(&folder);
    let hand = "0 key-lock off\n0 quantize off\n0.1 play\n0.5 loop-in\n0.9 loop-out\n2 loop-exit\n2.5 cue-down\n\
                2.6 cue-up\n3 play\n3.4 slip on\n3.5 scratch 0.3 100 2\n4 slip off\n4.5 end\n";
    let paused = "0 quantize off\n0.1 play\n0.8 play\n0.9 cue-down\n0.95 cue-up\n1.5 cue-down\n1.8 cue-up\n2 play\n\
                  2.5 cue-down\n2.6 cue-up\n3 play\n3.5 end\n";
    let stretched = "0 tempo 6\n0.1 play\n1.5 tempo -3\n2 bend 4\n2.3 bend 0\n3 end\n";
    for (name, script) in [("by hand", hand), ("paused", paused), ("key lock", stretched)] {
        let before = run(&folder, &track, script, &[]);
        assert_eq!((grid(&before), &before.report["search"]), (&json!(null), &json!(null)));
        // While a loop goes round, on a deck that is paused, and while the grains of key lock play.
        for find in ["find", "find:0.7", "find:1.2", "find:1.65"] {
            let after = run(&folder, &track, script, &["--beats", find]);
            assert_eq!(answer(&after), "sure");
            assert_eq!(after.hash(), before.hash(), "{name}: {find} changes the sound");
        }
    }
}

#[test]
fn beats_that_come_late_do_the_same_as_beats_that_were_known() {
    let folder = Folder::new();
    let track = steady(&folder);
    // Tiny loops, sizes, jumps and quantized presses, with and without key lock, and all of it again after a load.
    let script = "0.1 play\n2 loop 4\n3 halve\n3.6 double\n5 loop-exit\n5.3 jump 2\n6 loop-in\n6.9 loop-out\n8 loop-exit\n\
                  8.2 tempo 4\n8.4 loop 1/4\n9 loop-exit\n9.3 cue-down\n9.4 cue-up\n9.6 play\n10 key-lock off\n10.2 loop 2\n\
                  12 load\n12.1 play\n12.5 loop 1\n14 end\n";
    let late = run(&folder, &track, script, &["--beats", "find:1.3"]);
    let [bpm, first] = ["bpm", "first"].map(|name| grid(&late)[name].to_string());
    let known = run(&folder, &track, script, &["--bpm", &bpm, "--first", &first]);
    assert_eq!(late.hash(), known.hash());
    assert_eq!(late.report["track"]["beats"], known.report["track"]["beats"]);
    // Each time, and also with other blocks.
    let again = run(&folder, &track, script, &["--beats", "find:1.3", "--runs", "3"]);
    assert_eq!(again.hash(), late.hash());
    for block in ["64", "1000"] {
        let late = run(&folder, &track, script, &["--beats", "find:1.3", "--block", block]);
        let known = run(&folder, &track, script, &["--bpm", &bpm, "--first", &first, "--block", block]);
        assert_eq!(late.hash(), known.hash(), "blocks of {block}");
    }
    // The second round of the script has them from its start.
    let short = "0.1 play\n0.6 loop 1\n2 end\n";
    let rounds = run(&folder, &track, short, &["--beats", "find:1.5", "--seconds", "4"]);
    let known = run(&folder, &track, short, &["--bpm", &bpm, "--first", &first, "--seconds", "4"]);
    let half = rounds.sound.len() / 2 + 2_400;
    assert!(rounds.sound[half..] == known.sound[half..], "the second round doesn't know the beats");
    assert!(rounds.sound[..half] != known.sound[..half], "the first round knew the beats too early");
}

/// The last 24 of 144 beats are a third of a beat late, as after a bad cut.
fn cut() -> Vec<f64> {
    let mut beats = beats(144);
    beats[120..].iter_mut().for_each(|beat| *beat += GAP as f64 * 0.37);
    beats
}

#[test]
fn a_doubt_or_no_beat_leaves_the_deck_without_beats() {
    let folder = Folder::new();
    let script = "0 key-lock off\n0.1 play\n1 loop 4\n2 jump 4\n3 end\n";
    let wandering: Vec<f64> =
        (0..140).map(|beat| f64::from(beat * GAP as u32) * (1.0 + f64::from(beat) * 5e-4)).collect();
    for (name, track, wanted, says) in [
        ("cut", counted(70, &cut()), "unsure", "The player isn't sure where they are (perhaps"),
        ("wandering", counted(70, &wandering), "nothing", "The player found no steady beat"),
        ("noise", places(0, 30 * RATE as usize), "nothing", "The player found no steady beat"),
        ("silence", vec![[0.0; 2]; 30 * RATE as usize], "nothing", "The player found no steady beat"),
        ("short", counted(3, &beats(5)), "nothing", "The player found no steady beat"),
    ] {
        let track = folder.track(&format!("{name}.wav"), RATE, &track);
        let before = run(&folder, &track, script, &[]);
        let after = run(&folder, &track, script, &["--beats", "find"]);
        assert_eq!(answer(&after), wanted, "{name}: {}", after.report["search"]);
        assert_eq!((grid(&after), &after.report["search"]["came_at"]), (&json!(null), &json!(null)), "{name}");
        assert_eq!(after.hash(), before.hash(), "{name}: the loop or the jump did something");
        assert!(after.done.all().contains(says), "{name}: {}", after.done.all());
    }
}

#[test]
fn what_somebody_said_about_the_beats_always_wins() {
    let folder = Folder::new();
    let track = steady(&folder);
    let script = "0.1 play\n1 loop 1\n2 end\n";
    let same = |track: &str, options: &[&str], from: &str| {
        let before = run(&folder, track, script, options);
        let after = run(&folder, track, script, &[options, &["--beats", "find"]].concat());
        assert_eq!((answer(&after), &after.report["search"]["found"]), ("known", &json!(null)), "{options:?}");
        assert_eq!((grid(&after), after.hash()), (grid(&before), before.hash()), "{options:?}");
        assert_eq!(grid(&after)["from"], from);
    };
    same(&track, &["--bpm", "100", "--first", "0.2"], "options");
    // A tempo alone is a word of the owner too.
    same(&track, &["--bpm", "100"], "options");
    same("made-up:5", &[], "made_up");
    // Also beats with a doubt: the owner may have looked at them.
    let text = "bpm 124\nfirst 0.1\nnot sure: beats\n";
    folder.write("steady.wav.beats.txt", text);
    same(&track, &[], "beats_file");
    // The deck can't use these, and they still aren't unknown.
    let short = folder.track("short.wav", RATE, &counted(20, &beats(41)));
    folder.write("short.wav.beats.txt", "bpm 1\nfirst 59\n");
    let unusable = run(&folder, &short, script, &["--beats", "find"]);
    assert_eq!((answer(&unusable), grid(&unusable)), ("known", &json!(null)));
}

#[test]
fn nothing_is_ever_written_next_to_the_music() {
    let (folder, out) = (Folder::new(), Folder::new());
    let track = steady(&folder);
    let music = fs::read(&track).unwrap();
    let script = out.write("script.txt", "0.1 play\n0.5 end\n");
    let done = deck_play(&["run", "--runs", "1", "--script", &script, "--beats", "find", &track]);
    assert!(matches!(done.code, Some(0 | 1)) && done.out.contains("125.00 BPM"), "{}", done.all());
    let left: Vec<String> =
        fs::read_dir(folder.path("")).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    assert_eq!(left, ["steady.wav"]);
    assert!(fs::read(&track).unwrap() == music);
}

/// On the real clock. How long the finder takes depends on the computer, so the presses wait for a long time after it.
#[test]
fn in_real_time_the_sound_starts_at_once_and_the_beats_come_later() {
    let folder = Folder::new();
    let track = steady(&folder);
    let script = "0 key-lock off\n0.1 play\n0.5 loop 1\n6 loop 4\n9.5 end\n";
    let played = run(&folder, &track, script, &["--to", "clock", "--block", "1024", "--beats", "find:1.5"]);
    let came = played.report["search"]["came_at"].as_f64().expect("it found nothing in 9 seconds");
    assert!((1.5..5.5).contains(&came), "the beats came after {came} s");
    let found = counts(&played.sound);
    // A shared computer can lose a block, and then the sound has a hole. Only how far the track is ahead doesn't change.
    let first = found.first().expect("sound");
    assert!(first.place < 1_000 && first.at < frame(1.0), "the sound waited for the beats: {first:?}");
    if played.report["late"]["blocks"] == 0 {
        let turns: Vec<(u64, i64)> = found
            .windows(2)
            .map(|pair| (pair[0].end(), pair[1].ahead() - pair[0].ahead()))
            .filter(|(_, by)| *by != 0)
            .collect();
        assert!(!turns.is_empty() && turns.iter().all(|(at, _)| *at > frame(6.0)), "{turns:?}");
        assert!(turns.iter().all(|(_, by)| (by + 4 * GAP as i64).abs() <= 1), "{turns:?}");
        assert_eq!(played.report["late"]["presses"], 0);
    } else {
        eprintln!("This computer lost a block, so the loop wasn't checked: {}", played.report["late"]);
    }

    // A run that is over first says so.
    let short = run(&folder, &track, "0.1 play\n0.3 end\n", &["--to", "clock", "--beats", "find:9"]);
    assert_eq!((answer(&short), grid(&short)), ("not_finished", &json!(null)));
    assert!(short.done.all().contains("over before the player had found the beats"), "{}", short.done.all());
    // 0.3 s are 57 blocks, and the last one begins at 0.29867 s. Later beats never reach the deck, and the report says so.
    for (find, came) in [("find:0.298", true), ("find:0.299", false), ("find:0.3", false)] {
        let played = run(&folder, &track, "0.1 play\n0.3 end\n", &["--beats", find]);
        assert_eq!((answer(&played), grid(&played).is_object()), ("sure", came), "{find}");
        assert_eq!(played.report["search"]["came_at"].is_number(), came, "{find}");
        assert_eq!(played.done.all().contains("over before the beats came"), !came, "{find}: {}", played.done.all());
    }
}
