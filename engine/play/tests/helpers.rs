//! The tools of these tests, tested on their own: a mistake in them must not look like one of the program.

mod tools;

use deck_bench::tracks::{note, places};
use deck_core::{Frame, SILENCE};
use std::process::Command;
use std::time::{Duration, Instant};
use tools::*;

#[test]
fn a_track_is_read_back_bit_for_bit() {
    let folder = Folder::new();
    let frames = places(1_000, 20_000);
    let path = folder.track("track.wav", 44_100, &frames);
    let file = std::fs::read(&path).unwrap();
    assert_eq!(read_wav(&file), (44_100, frames.clone()));
    // The bench writes the same file, and the decoder reads the same numbers.
    let other = folder.path("other.wav");
    deck_bench::run::save(&frames, 44_100, other.as_ref()).unwrap();
    assert!(std::fs::read(&other).unwrap() == file);
    let (track, outcome) = deck_decode::open(path.as_ref()).unwrap().wait();
    let mut read = vec![SILENCE; frames.len()];
    assert_eq!((track.rate(), track.len(), outcome.cut), (44_100, Some(20_000), false));
    track.read(0, &mut read);
    assert!(read == frames);
}

#[test]
fn a_mono_track_is_read_by_the_decoder() {
    let folder = Folder::new();
    let path = folder.write("mono.wav", wav(8_000, 1, &[0.25, -0.5, 0.75]));
    let (track, _) = deck_decode::open(path.as_ref()).unwrap().wait();
    let mut read = [SILENCE; 3];
    track.read(0, &mut read);
    assert_eq!((track.rate(), read), (8_000, [[0.25, 0.25], [-0.5, -0.5], [0.75, 0.75]]));
}

#[test]
fn pieces_are_cut_at_silence_jumps_and_quieter_frames() {
    let track = places(0, 1_000);
    let mut sound: Vec<Frame> = vec![SILENCE; 10];
    sound.extend(&track[100..200]);
    sound.extend(&track[50..80]);
    sound.push([track[80][0] * 0.5, track[80][1] * 0.5]);
    sound.extend(&track[81..90]);
    let found = pieces(&sound);
    let expected = [(10, 100, 100), (110, 50, 30), (141, 81, 9)];
    assert_eq!(found, expected.map(|(at, place, frames)| Piece { at, place, frames }));
    assert_eq!(moments(&found, 60), [120]);
    assert_eq!(moments(&found, 80), [0; 0]);
    assert_eq!((found[0].end(), found[0].ahead(), found[1].ahead()), (110, 90, -60));
}

#[test]
fn the_pitch_of_a_note_is_right() {
    for hz in [100.0, 440.0, 457.6] {
        let found = pitch(&note(48_000, 24_000, hz, 0.5), 48_000);
        assert!((found - hz).abs() < 0.01, "{found} instead of {hz}");
    }
}

#[test]
fn the_folder_goes_away() {
    let folder = Folder::new();
    let path = folder.write("file", "text");
    assert!(exists(&path));
    assert_eq!(folder.without(&format!("no {path}")).trim_start_matches("no ").trim_matches(['/', '\\']), "file");
    drop(folder);
    assert!(!exists(&path));
}

#[cfg(unix)]
#[test]
fn a_program_that_hangs_is_stopped() {
    let limit = Duration::from_millis(200);
    assert!(finish(Command::new("sleep").arg("30"), Input::Closed, limit).is_none());
    // It waits for an end of its input that never comes.
    assert!(finish(&mut Command::new("cat"), Input::Silent, limit).is_none());
    // What it started goes on, and holds the output: first with it, and then without it.
    for line in ["sleep 30; true", "sleep 30 &"] {
        let start = Instant::now();
        assert!(finish(Command::new("sh").args(["-c", line]), Input::Closed, limit).is_none(), "{line}");
        assert!(start.elapsed() < Duration::from_secs(20), "{line}");
    }
}

#[cfg(unix)]
#[test]
fn a_program_gives_its_code_and_both_outputs() {
    let mut command = Command::new("sh");
    command.args(["-c", "cat; echo wrong >&2; exit 2"]);
    let done = finish(&mut command, Input::Text("right".into()), Duration::from_secs(20)).unwrap();
    assert_eq!((done.code, done.out.as_str(), done.err.as_str()), (Some(2), "right", "wrong\n"));
}
