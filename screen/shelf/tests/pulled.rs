//! Slow sticks, and one that is pulled out while a song loads. `stick.c` plays the stick, between this program and Linux.
#![cfg(target_os = "linux")]

mod common;

use common::{Folder, Heard, RATE, song, stick, wav};
use deck_catalogue::News;
use deck_shelf::{Place, Step, Ticket, Told};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

/// Runs the test with this name once more, with a stick of its own that needs 60 ms more for each reading. `fill` puts
/// something on it before. Gives the stick, and the file that pulls it out, inside of that second run only.
fn with_a_slow_stick(test: &str, fill: impl Fn(&PathBuf)) -> Option<(PathBuf, PathBuf)> {
    if let (Some(top), Some(gone)) = (std::env::var_os("STICK_DIR"), std::env::var_os("STICK_GONE")) {
        return Some((top.into(), gone.into()));
    }
    let folder = Folder::new();
    let (between, top) = (folder.at("stick.so"), folder.at("STICK"));
    let from = concat!(env!("CARGO_MANIFEST_DIR"), "/../program/tests/hostile/stick.c");
    let built = Command::new("cc").args(["-shared", "-fPIC", "-O1", "-o"]).arg(&between).args([from, "-ldl"]).status();
    assert!(built.expect("a C compiler").success());
    fill(&top);
    let mut again = Command::new(std::env::current_exe().unwrap());
    again.args(["--exact", test, "--nocapture"]).env("LD_PRELOAD", &between);
    again.env("STICK_DIR", &top).env("STICK_GONE", folder.at("gone")).env("STICK_SLOW", "60");
    assert!(again.status().unwrap().success(), "see above");
    None
}

/// How much of the song each waveform covers, in the order in which they came.
fn waves(heard: &Heard, ticket: Ticket) -> Vec<u64> {
    let wave = |step: &Step| match step {
        Step::Open(open) => open.wave.as_ref().map(|wave| wave.frames),
        Step::Wave(wave) => Some(wave.frames),
        _ => None,
    };
    heard.steps(ticket).into_iter().filter_map(wave).collect()
}

/// Rules W18, D7 and D9: the library knows how all of it looks. The file has the right length, and nobody can say that it is
/// another one.
#[test]
fn a_prepared_song_keeps_its_waveform_when_the_stick_is_pulled_out() {
    let test = "a_prepared_song_keeps_its_waveform_when_the_stick_is_pulled_out";
    let Some((top, gone)) = with_a_slow_stick(test, |top| drop(stick(top, vec![song(0)]))) else { return };
    let mut heard = Heard::new(Some(Place::Stick(top)));
    heard.ready();
    let ticket = heard.shelf.load(0);
    let opened = heard.opened(ticket);
    std::thread::sleep(Duration::from_millis(900));
    std::fs::write(gone, b"").unwrap();
    let whole = heard.step("end", ticket, |step| if let Step::End { whole } = step { Some(*whole) } else { None });
    std::thread::sleep(Duration::from_millis(1500));
    heard.quiet();
    let seconds = opened.track.decoded() / u64::from(RATE);
    assert!(!whole && (5..35).contains(&seconds), "{seconds} seconds were read");
    assert_eq!(waves(&heard, ticket), [40 * u64::from(RATE)], "the waveform of the library, and no other one");
    // The beats of this sound were found, and nobody knows its bars.
    let beats = heard.steps(ticket).into_iter().find_map(|step| match step {
        Step::Beats { bpm, first, .. } => Some((bpm.round(), *first)),
        _ => None,
    });
    assert_eq!(beats, Some((120.0, None)));
    // The lists still say what the library does.
    for told in &heard.all {
        match told {
            Told::News(News::Songs(songs)) if !songs.songs().is_empty() => {
                assert_eq!(songs.songs()[0].bpm, Some(120.0));
            }
            Told::News(News::Small { .. }) => panic!("a small waveform of a part"),
            _ => {}
        }
    }
}

/// Rule D14: somebody chooses a song before the list has its names, and the stick is slow.
#[test]
fn names_that_come_after_the_sound_are_told() {
    let test = "names_that_come_after_the_sound_are_told";
    let fill = |top: &PathBuf| {
        std::fs::create_dir_all(top).unwrap();
        for n in 0..3 {
            let mut file = wav(20.0, 120.0, 0.3, RATE);
            let mut names = b"INFO".to_vec();
            for (what, name) in [(b"INAM", format!("Late Light {n}")), (b"IART", "Ivo Ivo ".into())] {
                names.extend(what);
                names.extend((name.len() as u32).to_le_bytes());
                names.extend(name.as_bytes());
            }
            file.extend(b"LIST");
            file.extend((names.len() as u32).to_le_bytes());
            file.extend(names);
            std::fs::write(top.join(format!("{n}.wav")), file).unwrap();
        }
    };
    let Some((top, _)) = with_a_slow_stick(test, fill) else { return };
    let mut heard = Heard::new(Some(Place::Folder(top)));
    heard.songs();
    let ticket = heard.shelf.load(2);
    let opened = heard.opened(ticket);
    heard.quiet();
    assert_eq!(opened.song.title, "2", "the sound doesn't wait for a name");
    let names = heard.steps(ticket).into_iter().find_map(|step| match step {
        Step::Names(song) => Some((song.title.clone(), song.artist.clone(), song.seconds)),
        _ => None,
    });
    assert_eq!(names, Some(("Late Light 2".into(), "Ivo Ivo".into(), 20.0)));
}
