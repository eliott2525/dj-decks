//! The report tells the truth when something goes wrong, and the tool never harms a file or the terminal. An attack found
//! each of these after the first tests had passed.

mod tools;

use deck_bench::tracks::{low_notes, places};
use serde_json::{Value, json};
use std::fs;
use tools::*;

const SHORT: &str = "0.05 play\n0.2 end\n";

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or_else(|| panic!("{value} isn't a number"))
}

fn count(value: &Value) -> u64 {
    value.as_u64().unwrap_or_else(|| panic!("{value} isn't a count"))
}

/// Only the tests for Linux read one themselves.
#[cfg(target_os = "linux")]
fn read_report(path: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(path).expect("the report")).expect("a report in JSON")
}

#[test]
fn blocks_that_were_slow_in_one_run_are_never_called_nothing() {
    let folder = Folder::new();
    let script = folder.write("script.txt", SHORT);
    // The last one leaves 5 millionths of a second for each block. Any computer needs more now and then.
    for (rate, block, runs) in [("48000", "256", "1"), ("48000", "256", "3"), ("192000", "1", "3")] {
        let options = ["--script", &script, "--rate", rate, "--block", block, "--runs", runs];
        let (done, report) = report(&folder, "made-up:1", &options);
        let (late, time) = (&report["late"], &report["time"]);
        let (once, slowest, deadline) =
            (count(&late["once"]), number(&late["once_max_us"]), number(&time["deadline_us"]));
        // One microsecond for rounding.
        assert!(if once > 0 { slowest >= deadline - 1.0 } else { slowest <= deadline + 1.0 }, "{late}, {deadline} us");
        assert!(once >= count(&late["blocks"]), "{late}");
        assert!(slowest >= number(&time["max_us"]) - 1.0, "the slowest of any run: {late} and {time}");
        if runs == "1" {
            assert!((slowest - number(&time["max_us"])).abs() <= 1.0, "one run has one slowest block: {late}, {time}");
        }
        let calm = done.all().to_lowercase().contains("nothing was late");
        assert!(!calm || once == 0, "{once} blocks were late once, and the text says: {}", done.out);
    }
}

#[test]
fn a_track_and_its_beats_have_a_mark() {
    let folder = Folder::new();
    let frames = places(0, 48_000);
    let track = folder.track("one.wav", RATE, &frames);
    let copy = folder.track("copy.wav", RATE, &frames);
    let other = folder.track("other.wav", RATE, &places(7, 48_000));
    let longer = folder.write("longer.wav", [fs::read(&track).unwrap(), vec![0]].concat());
    let script = folder.write("script.txt", SHORT);
    let marks = |track: &str, options: &[&str]| {
        let report = report(&folder, track, &[&["--script", &script, "--runs", "1"], options].concat()).1;
        ["mark", "beats"].map(|name| {
            let mark = report["track"][name].as_str().unwrap_or_else(|| panic!("no {name}: {report}")).to_string();
            assert!(mark.len() == 4 && mark.chars().all(|c| c.is_ascii_alphanumeric()), "{name}: {mark:?}");
            mark
        })
    };
    let beats = ["--bpm", "120", "--first", "0"];
    let [mark, its_beats] = marks(&track, &beats);
    let same = [mark.clone(), its_beats.clone()];
    assert_eq!(marks(&track, &beats), same, "a second time");
    assert_eq!(marks(&copy, &beats), same, "the same sound under another name");
    assert_eq!(marks(&track, &[&beats[..], &["--block", "64"]].concat()), same, "another block");
    assert_eq!(marks(&track, &[&beats[..], &["--rate", "44100"]].concat()), same, "another rate of the card");
    let [another, beats_of_another] = marks(&other, &beats);
    assert!(another != mark && beats_of_another == its_beats, "another track of the same length, with the same beats");
    let [another, same_beats] = marks(&longer, &beats);
    assert!(another != mark && same_beats == its_beats, "the same sound, in a file with one more byte at its end");
    let made_up = marks("made-up:1", &[]);
    assert_eq!(marks("made-up:1", &["--block", "64"]), made_up, "a made-up track");
    assert_ne!(marks("made-up:2", &[])[0], made_up[0], "a longer made-up track");
    for other_beats in [["--bpm", "121", "--first", "0"], ["--bpm", "120", "--first", "0.1"]] {
        let [same_mark, moved] = marks(&track, &other_beats);
        assert!(same_mark == mark && moved != its_beats, "{other_beats:?}");
    }
}

fn compare(folder: &Folder, before: &Value, after: &Value) -> Done {
    let before = folder.write("before.json", before.to_string());
    let after = folder.write("after.json", after.to_string());
    deck_play(&["compare", &before, &after])
}

#[test]
fn compare_notices_another_track_and_other_beats() {
    let folder = Folder::new();
    let track = folder.track("one.wav", RATE, &places(0, 48_000));
    let other = folder.track("other.wav", RATE, &places(7, 48_000));
    let script = folder.write("script.txt", SHORT);
    let with = |track: &str, bpm: &str| {
        report(&folder, track, &["--script", &script, "--runs", "1", "--bpm", bpm, "--first", "0"]).1
    };
    let before = with(&track, "120");
    let again = compare(&folder, &before, &with(&track, "120"));
    assert_eq!(again.code, Some(0), "the same track again: {}", again.all());
    for (what, after) in [("another track", with(&other, "120")), ("other beats", with(&track, "121"))] {
        for (a, b) in [(&before, &after), (&after, &before)] {
            let done = compare(&folder, a, b);
            assert_eq!(done.code, Some(2), "{what}: {}", done.all());
            assert!(!done.err.trim().is_empty(), "{what}, without a message");
        }
    }
}

#[test]
fn compare_shows_what_else_changes_the_numbers() {
    let folder = Folder::new();
    let script = folder.write("script.txt", SHORT);
    let before = report(&folder, "made-up:1", &["--script", &script, "--runs", "1"]).1;
    let change = |path: &str, value: Value| {
        let mut report = before.clone();
        *report.pointer_mut(path).unwrap_or_else(|| panic!("{path} is missing")) = value;
        report
    };
    // Each is in the output of both, and in none of an ordinary one.
    for (path, a, b, words) in [
        ("/build/cpu_features", json!(["sse2"]), json!(["sse2", "madeup9"]), &["madeup9"][..]),
        ("/throttled", json!("0x50005"), json!("0x20002"), &["0x50005", "0x20002"]),
        ("/sound/broken", json!(73_911), json!(84_127), &["73911", "84127"]),
    ] {
        let done = compare(&folder, &change(path, a), &change(path, b));
        assert_eq!(done.code, Some(0), "{path}: {}", done.all());
        let text = done.all().replace([',', '\u{a0}', '\u{202f}'], "");
        let shown = words.iter().all(|word| text.contains(word));
        // A warning can name the thing, without the features themselves.
        let named = path.ends_with("features") && text.to_lowercase().contains("features");
        assert!(shown || named, "{path} isn't in the output: {}", done.all());
    }
    let plain = compare(&folder, &before, &before).all().to_lowercase();
    assert!(!plain.contains("features"), "a warning about features that are the same: {plain}");
}

#[test]
fn three_hundred_actions_at_one_moment_all_come() {
    let folder = Folder::new();
    let track = folder.track("placed.wav", RATE, &places(0, 2 * RATE as usize));
    // The switches change nothing in the end. Play is the last one in line.
    let switches = "0.1 quantize off\n0.1 quantize on\n".repeat(150);
    let played = play(&folder, &track, &format!("0 key-lock off\n{switches}0.1 play\n0.8 end\n"), &[]);
    let found = pieces(&played.sound);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].place, found[0].end()), (0, played.sound.len() as u64));
    assert_soon(found[0].at, 0.1);
}

#[test]
fn the_queue_holds_64_actions_and_the_next_one_is_late() {
    let folder = Folder::new();
    for (actions, late) in [(64, 0), (65, 1)] {
        let script = folder.write("script.txt", format!("{}0.2 end\n", "0.1 quantize on\n".repeat(actions)));
        let (done, report) = report(&folder, "made-up:1", &["--script", &script, "--runs", "1"]);
        assert_eq!(count(&report["late"]["presses"]), late, "{actions} actions: {}", report["late"]);
        assert_eq!(done.code, Some(late as i32), "{actions} actions: {}", done.all());
    }
}

#[test]
fn a_short_run_of_a_long_file_ends_before_all_is_decoded_and_knows_its_beats() {
    let folder = Folder::new();
    let short = concat!(env!("CARGO_MANIFEST_DIR"), "/../decode/tests/files/mp3_noxing.mp3");
    let short = fs::read(short).unwrap();
    let sound = short.windows(2).position(|two| two == [0xff, 0xfb]).expect("the first piece of the MP3");
    // A quarter of an hour. To decode it takes many times longer than to play a tenth of a second.
    let long = folder.write("long.mp3", short[sound..].repeat(1_800));
    let short = folder.write("short.mp3", &short);
    let script = folder.write("script.txt", "0.05 play\n0.1 end\n");
    let run = |track: &str, to: &[&str]| {
        report(&folder, track, &[&["--script", &script, "--bpm", "120", "--first", "0", "--to"], to].concat())
    };
    // Without a clock it plays only when all is there.
    let whole = run(&long, &["nowhere", "--runs", "1"]).1;
    let decoding = number(&whole["decode"]["whole_ms"]) / 1_000.0;
    // Another program can take the processor for a moment, but not three times.
    let ends_early = (0..3).any(|_| {
        let (quick, short) = run(&short, &["clock"]);
        let (done, long) = run(&long, &["clock"]);
        for (name, report) in [("beats", &short), ("beats", &whole), ("mark", &whole)] {
            assert_eq!(long["track"][name], report["track"][name], "{name}, when not all is decoded");
        }
        assert_ne!(long["track"]["mark"], short["track"]["mark"]);
        done.took.as_secs_f64() < quick.took.as_secs_f64() + decoding / 2.0
    });
    assert!(ends_early, "it waited until all was decoded, for {decoding} s");
}

#[test]
fn every_round_plays_when_a_hand_is_on_the_wheel_until_the_end() {
    let folder = Folder::new();
    let track = folder.track("low.wav", RATE, &low_notes(RATE, 2 * RATE as usize));
    // With and without Play before the hand, and a new track after Play.
    for load in ["0 load", "0.05 load", "0 play", "0 load\n0 play", "0.02 load\n0.02 play", "0.02 play\n0.05 load"] {
        let script = format!("0 key-lock off\n{load}\n0.1 scratch 0.4 100 4\n0.5 end\n");
        // Each round is 50 whole blocks.
        let sound = play(&folder, &track, &script, &["--block", "480", "--seconds", "2"]).sound;
        let rounds: Vec<_> = sound.chunks(frame(0.5) as usize).collect();
        assert_eq!((rounds.len(), rounds[3].len()), (4, rounds[0].len()));
        // What still falls from the round before is over by then.
        let from = frame(0.1) as usize;
        for (at, round) in rounds.iter().enumerate() {
            let pairs = round.as_flattened().iter().zip(rounds[0].as_flattened()).skip(2 * from);
            let most = pairs.fold(0.0f32, |most, (a, b)| most.max((a - b).abs()));
            assert!(!silent(&round[from..]), "{load}: round {at} is silent");
            // The README says -140 dB. This is -120.
            assert!(most < 1e-6, "{load}: round {at} differs by {most} from the first");
        }
    }
}

#[test]
fn a_block_over_a_quarter_of_a_second_and_a_script_under_10_ms_are_refused() {
    let folder = Folder::new();
    let script = folder.write("script.txt", SHORT);
    let with = |script: &str, block: &str| {
        deck_play(&["run", "--runs", "1", "--rate", "8000", "--block", block, "--script", script, "made-up:1"])
    };
    let refuses = |done: Done| assert!(done.code == Some(2) && !done.err.trim().is_empty(), "{:?}", done);
    refuses(with(&script, "2001"));
    assert!(matches!(with(&script, "2000").code, Some(0 | 1)));
    for (length, good) in [("0.009", false), ("0.001", false), ("0.01", true)] {
        let done = with(&folder.write("length.txt", format!("0 play\n{length} end\n")), "16");
        if good {
            assert!(matches!(done.code, Some(0 | 1)), "{length} s: {}", done.err);
        } else {
            refuses(done);
        }
    }
}

#[test]
fn an_output_never_writes_over_what_is_read() {
    let folder = Folder::new();
    let track = folder.track("track.wav", RATE, &places(0, 24_000));
    let beats = folder.write("track.wav.beats.txt", "bpm 120\nfirst 0\n");
    let script = folder.write("script.txt", SHORT);
    let inputs = [&track, &beats, &script];
    let before = inputs.map(|path| fs::read(path).unwrap());
    for (at, input) in inputs.iter().enumerate() {
        let link = folder.path(&format!("hard-{at}"));
        fs::hard_link(input, &link).unwrap();
        let mut names = vec![input.to_string(), link];
        if cfg!(unix) {
            let soft = folder.path(&format!("soft-{at}"));
            #[cfg(unix)]
            std::os::unix::fs::symlink(input, &soft).unwrap();
            names.push(soft);
        }
        for (name, option) in names.iter().flat_map(|name| [(name, "--save"), (name, "--json")]) {
            refused(&["run", "--runs", "1", "--script", &script, option, name, &track]);
            assert!(inputs.map(|path| fs::read(path).unwrap()) == before, "{option} {name} changed a file");
        }
    }
}

#[test]
fn the_sound_and_the_report_never_go_to_one_file() {
    let folder = Folder::new();
    let script = folder.write("script.txt", SHORT);
    let old = folder.write("old", "Something from yesterday.");
    let link = folder.path("link");
    fs::hard_link(&old, &link).unwrap();
    for (save, json) in [(&old, &link), (&link, &old), (&old, &old)] {
        refused(&["run", "--runs", "1", "--script", &script, "--save", save, "--json", json, "made-up:1"]);
        assert_eq!(fs::read_to_string(&old).unwrap(), "Something from yesterday.");
    }
    // A file that isn't there yet.
    let new = folder.path("new");
    refused(&["run", "--runs", "1", "--script", &script, "--save", &new, "--json", &new, "made-up:1"]);
}

/// What needs signals, pipes and devices.
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::io::{Read, Write};
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    const PROGRAM: &str = env!("CARGO_BIN_EXE_deck-play");
    /// For everything that must come some day. No test waits so long when all is well.
    const PATIENT: Duration = Duration::from_secs(20);

    /// What a line for the shell writes. It must work.
    fn shell(line: &str) -> String {
        let done = finish(Command::new("sh").args(["-c", line]), Input::Closed, PATIENT);
        let done = done.unwrap_or_else(|| panic!("{line} hangs"));
        assert_eq!(done.code, Some(0), "{line}: {}", done.err);
        done.out
    }

    fn signal(name: &str, pid: u32) {
        shell(&format!("kill -{name} {pid}"));
    }

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < PATIENT, "never came: {what}");
            sleep(Duration::from_millis(10));
        }
    }

    /// How often the thread that woke up most has waited for something. At the clock, that is once per block.
    fn wakes(pid: u32) -> u64 {
        let Ok(tasks) = fs::read_dir(format!("/proc/{pid}/task")) else { return 0 };
        let count = |status: String| {
            status.lines().find_map(|line| line.strip_prefix("voluntary_ctxt_switches:")?.trim().parse().ok())
        };
        let each = tasks.flatten().filter_map(|task| count(fs::read_to_string(task.path().join("status")).ok()?));
        each.max().unwrap_or(0)
    }

    /// Plays this long at the clock, and stands still for a time in the middle of it.
    fn stopped(length: f64, still: f64) {
        let folder = Folder::new();
        let script = folder.write("script.txt", format!("0.1 play\n{length} end\n"));
        let json = folder.path("report.json");
        let mut child = Command::new(PROGRAM)
            .args(["run", "--to", "clock", "--script", &script, "--json", &json, "made-up:5"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        // A third of a second is made by then.
        until("60 blocks", || wakes(child.id()) >= 60);
        signal("STOP", child.id());
        sleep(Duration::from_secs_f64(still));
        signal("CONT", child.id());
        let code = wait(&mut child, PATIENT).expect("it ends").code();
        let report = read_report(&json);
        let (late, made) = (&report["late"], number(&report["seconds"]));
        let left_out = count(&late["left_out"]) as f64 * number(&report["block"]) / number(&report["rate"]);
        let gone = left_out + number(&late["stood_still_ms"]) / 1000.0;
        assert_eq!(code, Some(1), "{length} s with {still} s without sound: {late}");
        assert!((made + gone - length).abs() < 0.1, "{made} s made and {gone} s gone of {length} s: {late}");
        // It could have been stopped a little later than the 60th block, but it stood still.
        assert!(gone > still.min(length - 1.0) - 0.2, "only {gone} s are missing: {late}");
    }

    #[test]
    fn a_hole_of_a_second_is_counted() {
        stopped(3.0, 1.0);
    }

    #[test]
    fn a_hole_of_two_seconds_and_a_half_is_counted() {
        stopped(5.0, 2.5);
    }

    #[test]
    fn a_hole_up_to_the_end_is_counted() {
        stopped(2.0, 2.5);
    }

    #[test]
    fn a_report_that_finds_no_room_ends_with_2_and_the_text_still_comes() {
        let folder = Folder::new();
        let script = folder.write("script.txt", SHORT);
        let done = refused(&["run", "--runs", "1", "--script", &script, "--json", "/dev/full", "made-up:1"]);
        assert!(done.out.lines().next().is_some_and(|line| line.contains("nowhere")), "no text: {}", done.all());
    }

    #[test]
    fn a_sound_that_finds_no_room_ends_with_2_and_the_report_still_comes() {
        let folder = Folder::new();
        let script = folder.write("script.txt", "0.1 play\n1 end\n");
        let (saved, json) = (folder.path("saved.wav"), folder.path("report.json"));
        // Files of this program can't be longer than 100 or 200 kB. The sound needs 384, and the report a few.
        let line = "trap '' XFSZ; ulimit -f 200; exec \"$0\" \"$@\"";
        let mut command = Command::new("sh");
        command.args(["-c", line, PROGRAM, "run", "--runs", "1", "--script", &script]);
        command.args(["--save", &saved, "--json", &json, "made-up:1"]);
        let done = finish(&mut command, Input::Closed, PATIENT).expect("it ends");
        assert_eq!(done.code, Some(2), "{}", done.all());
        assert!(!done.err.trim().is_empty() && !done.all().contains("panicked"), "{}", done.err);
        assert!(done.out.lines().next().is_some_and(|line| line.contains("nowhere")), "no text: {}", done.all());
        assert_eq!(read_report(&json)["tool"], "deck-play");
    }

    fn pipe(folder: &Folder) -> String {
        let path = folder.path("pipe");
        shell(&format!("mkfifo '{path}'"));
        path
    }

    fn into_pipe(script: &str, pipe: &str) -> Option<Done> {
        let mut command = Command::new(PROGRAM);
        command.args(["run", "--runs", "1", "--script", script, "--json", pipe, "made-up:1"]);
        finish(&mut command, Input::Closed, PATIENT)
    }

    #[test]
    fn a_pipe_that_somebody_reads_gets_the_whole_report() {
        let folder = Folder::new();
        let (script, pipe) = (folder.write("script.txt", SHORT), pipe(&folder));
        let read = folder.path("read.json");
        let mut reader = Command::new("cat").arg(&pipe).stdout(fs::File::create(&read).unwrap()).spawn().unwrap();
        // It reads as soon as it sleeps: `cat` waits there for somebody who writes.
        let state = format!("/proc/{}/stat", reader.id());
        let sleeps = || fs::read_to_string(&state).is_ok_and(|text| text.contains("(cat) S"));
        until("the reader", || sleeps() && (sleep(Duration::from_millis(50)), sleeps()).1);
        let done = into_pipe(&script, &pipe);
        let end = wait(&mut reader, PATIENT);
        let done = done.expect("it ends");
        assert!(matches!(done.code, Some(0 | 1)), "{}", done.all());
        assert!(end.is_some(), "the reader never sees the end");
        assert_eq!(read_report(&read)["tool"], "deck-play");
    }

    #[test]
    fn a_pipe_that_nobody_reads_is_refused_and_never_hangs() {
        let folder = Folder::new();
        let (script, pipe) = (folder.write("script.txt", SHORT), pipe(&folder));
        let done = into_pipe(&script, &pipe).expect("it ends, and doesn't wait for a reader");
        assert!(done.code == Some(2) && !done.err.trim().is_empty(), "{done:?}");
    }

    #[test]
    fn the_report_never_goes_into_the_file_that_gets_the_text() {
        let folder = Folder::new();
        let script = folder.write("script.txt", SHORT);
        let old = folder.write("old.txt", "Something from yesterday.\n");
        let run = |to: &str, options: &str| {
            let line = format!("'{PROGRAM}' run --json /dev/stdout --script '{script}' {options} made-up:1 {to}");
            finish(Command::new("sh").args(["-c", &line]), Input::Closed, PATIENT).expect("it ends")
        };
        // It would play for a minute. It says no before that.
        let done = run(&format!(">>'{old}'"), "--to clock --seconds 60");
        assert!(done.code == Some(2) && !done.err.trim().is_empty(), "{done:?}");
        assert_eq!(fs::read_to_string(&old).unwrap(), "Something from yesterday.\n");
        let done = run("| cat", "--runs 1");
        assert!(done.out.contains("\"deck-play\""), "no report in the pipe: {}", done.all());
        let done = run(">/dev/null", "--runs 1");
        assert!(matches!(done.code, Some(0 | 1)), "{done:?}");
    }

    /// `keys` in a pretend terminal, with the state of the terminal before and after.
    struct Terminal {
        folder: Folder,
        script: Child,
        /// The process of deck-play itself, or 0 when it isn't known yet.
        pid: u32,
    }

    /// A test that fails leaves nothing behind that goes on playing.
    impl Drop for Terminal {
        fn drop(&mut self) {
            let _ = self.script.kill();
            let _ = self.script.wait();
            if self.pid != 0 && std::thread::panicking() {
                let line = format!("kill -KILL {}", self.pid);
                let _ = Command::new("sh").args(["-c", &line]).stderr(Stdio::null()).status();
            }
        }
    }

    fn state_of(terminal: &str) -> String {
        shell(&format!("stty -a -F '{terminal}'"))
    }

    impl Terminal {
        /// Returns once the program has the terminal for itself, and plays.
        fn new() -> Terminal {
            let folder = Folder::new();
            let file = |name: &str| folder.path(name);
            let line = format!(
                "tty >'{}'; stty -a >'{}'; sh -c 'echo $$ >\"$0\"; exec \"$@\"' '{}' '{PROGRAM}' keys --to clock \
                 --json '{}' made-up:20; echo $? >'{}'; stty -a >'{}'",
                file("tty"),
                file("before"),
                file("pid"),
                file("report.json"),
                file("code"),
                file("after")
            );
            let mut script = Command::new("script")
                .args(["-q", "-c", &line, "/dev/null"])
                .envs([("TERM", "xterm"), ("SHELL", "/bin/sh")])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .expect("the program `script`");
            let mut stdout = script.stdout.take().unwrap();
            let (send, screen) = mpsc::channel();
            std::thread::spawn(move || {
                let mut some = [0; 4_096];
                while let Ok(count @ 1..) = stdout.read(&mut some) {
                    let _ = send.send(count);
                }
            });
            let mut terminal = Terminal { folder, script, pid: 0 };
            until("the process", || {
                terminal.pid = terminal.read("pid").trim().parse().unwrap_or(0);
                terminal.pid != 0
            });
            screen.recv_timeout(PATIENT).expect("something on the screen");
            let (tty, before) = (terminal.read("tty"), terminal.read("before"));
            until("a terminal that the program has changed", || state_of(tty.trim()) != before);
            terminal.script.stdin.as_mut().unwrap().write_all(b" ").unwrap();
            sleep(Duration::from_millis(500));
            terminal
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.folder.path(name)).unwrap_or_default()
        }
    }

    #[test]
    fn a_signal_ends_keys_with_a_report_and_the_terminal_as_it_was() {
        std::thread::scope(|scope| {
            for name in ["TERM", "HUP", "INT"] {
                scope.spawn(move || {
                    let mut terminal = Terminal::new();
                    signal(name, terminal.pid);
                    assert!(wait(&mut terminal.script, PATIENT).is_some(), "SIG{name}: it doesn't end");
                    let read = |file: &str| terminal.read(file);
                    // A block can be late on a busy machine.
                    assert!(matches!(read("code").trim(), "0" | "1"), "SIG{name}: end code {}", read("code"));
                    assert_eq!(read("before"), read("after"), "SIG{name}: the terminal");
                    let report = read_report(&terminal.folder.path("report.json"));
                    assert!(report["to"] == "clock" && number(&report["seconds"]) > 0.0, "SIG{name}: {report}");
                });
            }
        });
    }

    #[test]
    fn keys_gives_its_report_when_the_terminal_is_closed() {
        let mut terminal = Terminal::new();
        signal("KILL", terminal.script.id());
        assert!(wait(&mut terminal.script, PATIENT).is_some());
        let json = terminal.folder.path("report.json");
        let whole = || fs::read_to_string(&json).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
        until("a report", || whole().is_some());
        until("the end of the program", || !PathBuf::from(format!("/proc/{}", terminal.pid)).exists());
        assert_eq!(whole().unwrap()["to"], "clock");
    }

    /// A project with nothing in it but `before-after.sh`, and a pretend `cargo` that builds a pretend deck-play.
    struct Project(Folder);

    /// Says that it was called, waits up to 10 seconds as long as there is a file `wait`, and puts a program where cargo
    /// would. Each one has its own number.
    const CARGO: &str = r#"#!/bin/sh
echo "$@" >>"$PROJECT/cargo-called"
tries=0
while [ -e "$PROJECT/wait" ] && [ $tries -lt 100 ]; do /bin/sleep 0.1; tries=$((tries + 1)); done
: "${CARGO_TARGET_DIR:=$PWD/target}"
mkdir -p "$CARGO_TARGET_DIR/release"
cp "$PROJECT/pretend" "$CARGO_TARGET_DIR/release/deck-play"
echo ": $(wc -l <"$PROJECT/cargo-called")" >>"$CARGO_TARGET_DIR/release/deck-play"
"#;

    /// `run` writes a report with the number of this program, and `compare` refuses when there is a file `refuse`. With a
    /// file `other-build`, `run` also does what is in there.
    const PRETEND: &str = r#"#!/bin/sh
if [ "$1" = compare ]; then
  [ ! -e "$PROJECT/refuse" ] || { echo "Another track." >&2; exit 2; }
  exit 0
fi
[ ! -e "$PROJECT/other-build" ] || . "$PROJECT/other-build"
number=$(sed -n '$s/^: *//p' "$0")
while [ $# -gt 0 ]; do [ "$1" != --json ] || echo "{\"build\": $number}" >"$2"; shift; done
"#;

    impl Project {
        fn new() -> Project {
            let folder = Folder::new();
            for name in ["bin", "engine", "engine/play", "engine/load", "engine/decode"] {
                fs::create_dir(folder.path(name)).unwrap();
            }
            folder.write("engine/Cargo.toml", "[workspace]\nmembers = [\"play\"]\n");
            folder.write("engine/Cargo.lock", "");
            folder.write("pretend", PRETEND);
            folder.write("bin/cargo", CARGO);
            // Nobody has to wait until this computer is cool.
            folder.write("bin/sleep", "#!/bin/sh\n");
            fs::copy(
                concat!(env!("CARGO_MANIFEST_DIR"), "/before-after.sh"),
                folder.path("engine/play/before-after.sh"),
            )
            .unwrap();
            shell(&format!(
                "cd '{}' && chmod +x bin/* pretend && git init -q . && git add engine && \
                 git -c user.name=nobody -c user.email=nobody commit -qm test",
                folder.path("")
            ));
            Project(folder)
        }

        fn command(&self, options: &[&str]) -> Command {
            let mut command = Command::new("sh");
            command.arg(self.0.path("engine/play/before-after.sh")).args(["--old", "HEAD"]).args(options);
            let path = format!("{}:{}", self.0.path("bin"), std::env::var("PATH").unwrap());
            command.env("PATH", path).env("PROJECT", self.0.path("").trim_end_matches('/'));
            command
        }

        fn run(&self, options: &[&str]) -> Done {
            finish(&mut self.command(options), Input::Closed, PATIENT).unwrap_or_else(|| panic!("{options:?} hangs"))
        }

        fn refuses(&self, options: &[&str], word: &str) {
            let done = self.run(options);
            assert_eq!(done.code, Some(2), "{options:?}: {}", done.all());
            assert!(done.err.contains(word), "{options:?} without the word {word:?}: {}", done.err);
        }

        /// How often it has called cargo.
        fn built(&self) -> usize {
            fs::read_to_string(self.0.path("cargo-called")).unwrap_or_default().lines().count()
        }
    }

    #[test]
    fn before_after_puts_its_reports_in_a_new_or_an_empty_folder() {
        let project = Project::new();
        let full = project.0.path("full");
        fs::create_dir(&full).unwrap();
        project.0.write("full/old.txt", "Something from yesterday.");
        project.refuses(&["--rounds", "1", "--out", &full], "full");
        assert_eq!(fs::read_dir(&full).unwrap().count(), 1, "nothing new in that folder");
        fs::create_dir(project.0.path("empty")).unwrap();
        for name in ["empty", "new"] {
            let out = project.0.path(name);
            let done = project.run(&["--rounds", "1", "--out", &out]);
            assert_eq!(done.code, Some(0), "{name}: {}", done.all());
            assert!(fs::read_dir(&out).unwrap().count() >= 2, "a report of each version");
        }
    }

    #[test]
    fn before_after_refuses_a_number_that_is_none() {
        let project = Project::new();
        for option in ["--rounds", "--minutes", "--busy"] {
            for value in ["08", "-1", "1.5", "two", ""] {
                project.refuses(&[option, value], option);
            }
        }
        assert_eq!(project.built(), 0, "it builds for minutes, and complains only then");
    }

    #[test]
    fn before_after_runs_only_once_at_a_time() {
        let project = Project::new();
        let hold = project.0.write("wait", "");
        let out = project.0.path("first");
        let mut first = project.command(&["--rounds", "1", "--out", &out]);
        let mut first = first.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        until("the first one builds", || project.built() > 0);
        let second = project.run(&["--rounds", "1", "--out", &project.0.path("second")]);
        let built = project.built();
        fs::remove_file(hold).unwrap();
        let end = wait(&mut first, PATIENT).expect("the first one ends");
        assert_eq!(built, 1, "the second one builds too, while the first one still does");
        assert_eq!(second.code, Some(2), "{}", second.all());
        assert!(!second.err.trim().is_empty(), "without a word");
        assert_eq!(end.code(), Some(0), "the first one goes on as if nothing had been");
        // The next one can run again.
        assert_eq!(project.run(&["--rounds", "1", "--out", &project.0.path("third")]).code, Some(0));
    }

    #[test]
    fn before_after_plays_what_it_built_when_another_build_comes_between() {
        let programs = "\"$PROJECT\"/engine/target/release/deck-play \
                        \"$PROJECT\"/engine/target/before-after/target/release/deck-play";
        let put = "rm -f \"$program\"; { cat \"$PROJECT/pretend\"; echo ': 99'; } >\"$program\"; chmod +x \"$program\"";
        for other in [format!("for program in {programs}; do {put}; done"), format!("rm -f {programs}")] {
            let project = Project::new();
            project.0.write("other-build", &other);
            let out = project.0.path("reports");
            let done = project.run(&["--rounds", "2", "--out", &out]);
            assert_eq!(done.code, Some(0), "{other}: {}", done.all());
            assert_eq!(project.built(), 2);
            // The new version is built first.
            for (version, number) in [("new", 1), ("old", 2)] {
                for name in ["block256-1", "block256-2", "block64-1", "block64-2"] {
                    let report = read_report(&format!("{out}/{name}-{version}.json"));
                    assert_eq!(report["build"], number, "{name}-{version} comes from another program: {other}");
                }
            }
        }
    }

    #[test]
    fn before_after_says_when_the_reports_can_not_be_compared() {
        let project = Project::new();
        project.0.write("refuse", "");
        let done = project.run(&["--rounds", "1", "--out", &project.0.path("reports")]);
        assert_eq!(done.code, Some(2), "{}", done.all());
        assert!(done.err.to_lowercase().contains("compare"), "{}", done.all());
    }
}
