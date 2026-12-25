//! `keys`, without a terminal and through a pretend one.

mod tools;

use tools::*;

#[test]
fn keys_without_a_terminal_ends_with_a_message() {
    // Its input is at its end, or it is a pipe on which nothing comes, or one with the right letters in it.
    for input in [Input::Closed, Input::Silent, Input::Text(" lc".into())] {
        let done = deck_play_with(&["keys", "--to", "clock", "made-up:2"], input);
        assert_ne!(done.code, Some(0), "{}", done.all());
        assert!(!done.err.trim().is_empty(), "it ends without a message");
    }
}

#[test]
fn keys_checks_its_options_too() {
    for wrong in [&["--to", "radio"][..], &["--block", "0"], &["--loud"]] {
        refused(&[&["keys"], wrong, &["made-up:2"]].concat());
    }
}

/// `script` is on every Ubuntu machine. It gives a program a terminal, and types what comes on its own input.
#[cfg(target_os = "linux")]
mod terminal {
    use super::tools::stick::{SONG, Stick};
    use super::*;
    use deck_bench::tracks::{kicks, places};
    use serde_json::Value;
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    /// What a hand does at a terminal.
    enum Do<'a> {
        /// Types this key, after a time in seconds.
        Type(f64, &'a str),
        /// Waits until these words were on the screen.
        See(&'a str),
    }

    /// Types these keys, each after its time in seconds, and waits for the end.
    fn type_keys(folder: &Folder, track: &str, saved: &str, keys: &[(f64, &str)]) -> Value {
        let keys: Vec<Do> = keys.iter().map(|(after, key)| Do::Type(*after, key)).collect();
        sit(folder, track, saved, "--bpm 480 --first 0", &keys).0
    }

    /// The same with other options for the beats. Also gives what was on the screen.
    fn sit(folder: &Folder, track: &str, saved: &str, beats: &str, doing: &[Do]) -> (Value, String) {
        let json = folder.path("keys.json");
        // The paths are ours, and have nothing in them that a shell would change.
        let program = env!("CARGO_BIN_EXE_deck-play");
        let line = format!("'{program}' keys --to clock {beats} --save '{saved}' --json '{json}' '{track}'");
        let mut terminal = Command::new("script")
            .args(["-q", "-e", "-c", &line, "/dev/null"])
            .env("TERM", "xterm")
            .env("SHELL", "/bin/sh")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the program `script`");
        let (mut stdin, mut stdout) = (terminal.stdin.take().unwrap(), terminal.stdout.take().unwrap());
        let (send, screen) = mpsc::channel();
        std::thread::spawn(move || {
            let mut some = [0; 4_096];
            while let Ok(count @ 1..) = stdout.read(&mut some) {
                let _ = send.send(some[..count].to_vec());
            }
        });
        // It is ready once it has written its first line.
        let mut text = screen.recv_timeout(Duration::from_secs(60)).expect("something on the screen");
        for one in doing {
            match one {
                Do::Type(after, key) => {
                    sleep(Duration::from_secs_f64(*after));
                    let _ = stdin.write_all(key.as_bytes());
                    let _ = stdin.flush();
                }
                Do::See(words) => {
                    let begun = Instant::now();
                    while !String::from_utf8_lossy(&text).contains(words) {
                        // The line on the screen never stops, so silence alone doesn't end this.
                        let more = screen.recv_timeout(Duration::from_secs(30)).unwrap_or_default();
                        if more.is_empty() || begun.elapsed() > Duration::from_secs(60) {
                            let _ = terminal.kill();
                            panic!("'{words}' is never on the screen: {}", String::from_utf8_lossy(&text));
                        }
                        text.extend(more);
                    }
                }
            }
        }
        let status = wait(&mut terminal, Duration::from_secs(30));
        text.extend(screen.try_iter().flatten());
        let text = String::from_utf8_lossy(&text).into_owned();
        assert!(status.is_some(), "it doesn't end: {text}");
        assert!(!text.contains("panicked"), "{text}");
        assert!(exists(&json), "no report at the end: {text}");
        (serde_json::from_str(&std::fs::read_to_string(&json).unwrap()).expect("a report in JSON"), text)
    }

    #[test]
    fn the_beats_of_a_raw_track_come_while_it_plays_and_then_l_loops() {
        let folder = Folder::new();
        // 125 beats per minute, the first one at 0.3 s.
        let beats: Vec<f64> = (0..83).map(|beat| f64::from(14_400 + beat * 23_040)).collect();
        let track = folder.track("raw.wav", RATE, &kicks(RATE, 40 * RATE as usize, &beats));
        let doing = [
            Do::See("looking for the beats"),
            Do::Type(0.1, " "),
            Do::See("playing"),
            // Nobody knows the beats yet, so this does nothing.
            Do::Type(0.1, "l"),
            Do::See("Beats: 125.00 BPM"),
            Do::See("  beat "),
            Do::Type(0.1, "l"),
            Do::See("LOOP 4"),
            Do::Type(0.1, "\x1b"),
        ];
        let (report, screen) = sit(&folder, &track, &folder.path("keys.wav"), "--beats find:1.5", &doing);
        assert_eq!((&report["search"]["answer"], &report["track"]["grid"]["from"]), (&"sure".into(), &"player".into()));
        assert!(report["search"]["came_at"].as_f64().unwrap() >= 1.5);
        let (before, after) = screen.split_once("Beats: 125.00 BPM").unwrap();
        assert!(!before.contains("LOOP") && !after.contains("looking for"), "{screen}");
    }

    #[test]
    fn the_next_song_of_a_stick_replaces_one_that_plays_only_after_a_second_press() {
        let stick = Stick::new(&[("Night", 20), ("Day", 20)]);
        let doing = [
            Do::See("Song:  Night"),
            Do::Type(0.3, " "),
            Do::See("playing"),
            Do::Type(0.3, "."),
            Do::See("Press the same key again to replace it"),
            // The computer repeats a key that is held. This is too soon for a second press.
            Do::Type(0.01, "."),
            Do::Type(0.5, "."),
            Do::See("Loads: Day"),
            Do::See("Song:  Day"),
            Do::See("paused  0:00.0"),
            Do::Type(0.2, " "),
            Do::See("playing 0:00."),
            Do::Type(0.3, "\x1b"),
        ];
        let options = format!("--stick '{}'", stick.folder.path("stick"));
        let saved = stick.folder.path("keys.wav");
        let (report, screen) = sit(&stick.folder, "night", &saved, &options, &doing);
        assert_eq!(report["loads"].as_array().unwrap().len(), 2, "{screen}");
        let (_, sound) = read_wav(&std::fs::read(&saved).unwrap());
        let songs: Vec<u64> = pieces(&sound)
            .iter()
            .filter(|piece| piece.frames > u64::from(RATE) / 20)
            .map(|piece| piece.place / SONG)
            .collect();
        assert_eq!(songs, [0, 1], "{screen}");
        // Night has played on until Day was there, also while the question was on the screen.
        assert!(pieces(&sound)[0].frames > u64::from(RATE) / 2, "{screen}");
    }

    #[test]
    fn space_l_c_and_esc_play_loop_cue_and_end() {
        let folder = Folder::new();
        let track = folder.track("placed.wav", RATE, &places(0, 20 * RATE as usize));
        let saved = folder.path("keys.wav");
        // With 480 beats per minute, the loop of 4 beats lasts half a second.
        let keys = [(0.5, " "), (0.6, "l"), (1.6, "c"), (0.6, "\x1b")];
        let report = type_keys(&folder, &track, &saved, &keys);
        assert_eq!((&report["to"], &report["real_time"]), (&"clock".into(), &true.into()));
        let (_, sound) = read_wav(&std::fs::read(&saved).unwrap());
        assert_eq!(report["sound"]["frames"].as_u64(), Some(sound.len() as u64));
        let found: Vec<Piece> = pieces(&sound).into_iter().filter(|piece| piece.frames >= 100).collect();
        // Space: from the first frame on. L: back by the length of the loop. C: back to the cue point, and silent.
        assert_eq!(found.first().map(|piece| piece.place), Some(0), "{found:?}");
        let back = found.windows(2).filter(|pair| pair[0].ahead() - pair[1].ahead() == 24_000).count();
        assert!(back >= 1, "a loop of 4 beats: {found:?}");
        let end = found.last().unwrap().end() as usize;
        assert!(end + 9_600 < sound.len() && silent(&sound[end + 480..]), "Cue stops the track: {found:?}");
    }

    #[test]
    fn ctrl_c_ends_it_with_a_report_too() {
        let folder = Folder::new();
        let track = folder.track("placed.wav", RATE, &places(0, 5 * RATE as usize));
        let report = type_keys(&folder, &track, &folder.path("keys.wav"), &[(0.4, " "), (0.5, "\x03")]);
        assert_eq!(report["to"], "clock");
    }
}
