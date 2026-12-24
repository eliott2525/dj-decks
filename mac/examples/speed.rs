//! How long new songs take on this computer, with the same two passes as in the app but without a window:
//!
//! ```text
//! cargo run --release --example speed -- MODEL|none FOLDER
//! ```
//!
//! It makes a new library in the temporary folder and removes it afterwards. The music is only read.
#![allow(dead_code)]
#[path = "../src"]
mod app {
    pub mod audio;
    pub mod library;
    pub mod passes;
}

use app::{audio, library, passes};
use decks_analyse::{beats, beats_version};
use decks_home::Home;
use library::Look;
use passes::{Around, Ears, Event, Passes, threads};
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [model, folder] = &args[..] else { panic!("say what to measure: see the first lines of this file") };
    let model = (model != "none").then(|| PathBuf::from(model));
    let dir = std::env::temp_dir().join(format!("decks speed {}", std::process::id()));
    let (send, told) = channel();
    let (events, reply) = (send.clone(), send);
    let listens = model.is_some();
    let start = Instant::now();
    let passes = Passes::start(Around {
        dir: dir.clone(),
        ears: model.map(|file| -> Ears { Box::new(move || beats(Some(&file), 2)) }),
        threads: threads(),
        sounding: Box::new(|| false),
        wanted: Box::new(Vec::new),
        tell: Box::new(move |event| drop(events.send((start.elapsed(), Ok(event))))),
    });
    passes.begin(
        Look::Folder(folder.into()),
        Box::new(move |result| drop(reply.send((start.elapsed(), Err(result.expect("the first pass ends")))))),
    );
    let (mut songs, mut heard, mut first) = (0, 0, true);
    for (time, news) in told {
        let time = time.as_secs_f64();
        match news {
            Ok(Event::Song(_)) if first => {
                songs += 1;
                println!("{time:7.1} s  {songs} ready");
            }
            Ok(Event::Song(_)) => {
                heard += 1;
                println!("{time:7.1} s  {heard} heard by the AI model");
            }
            Err(result) => {
                first = false;
                let entries = Home::open(&dir).unwrap().entries().unwrap();
                assert!(entries.len() == songs && entries.iter().all(|entry| entry.missing.is_empty()), "{result}");
                println!("{time:7.1} s  ALL {songs} HAVE BPM, KEY AND WAVEFORM ({} at once)", threads());
                if !listens {
                    break;
                }
            }
            Ok(Event::Listening { on: false, warnings, error }) => {
                let entries = Home::open(&dir).unwrap().entries().unwrap();
                let done = entries.iter().filter(|entry| entry.beats_version == beats_version(true)).count();
                assert!(done == songs && error.is_none(), "{done} of {songs}: {warnings:?} {error:?}");
                println!("{time:7.1} s  THE AI MODEL HAS HEARD ALL {done}");
                break;
            }
            Ok(_) => {}
        }
    }
    passes.finish();
    std::fs::remove_dir_all(dir).unwrap();
}
