//! The three analysers that we have.

use crate::{Analyser, Answer};
use bar_finder::Model;
use beat_finder::{Bar, Found, Heard, find, find_with};
use deck_core::Track;
use decks_types::{Grid, Key};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::Duration;

/// The usual name of the file with the AI model.
pub const MODEL: &str = "beat_this.onnx";

/// The beat finder has no number of its own. This one goes up when its answers can change. See [`beats`].
const BEATS: u32 = 1;
/// Added to the number when the AI model listens. So an answer with the model is newer than each one without it, also
/// than one of a later beat finder, and is never replaced by it (rule A9).
const LISTENED: u32 = 1_000_000;
/// Below this, the beats are a doubt. The same number as in the test window.
const SURE: f64 = 0.8;
/// No music has fewer frames per second. A damaged file can say anything.
const SLOWEST: u32 = 4_000;

/// Refuses a track that no analysis can work with.
fn check(track: &Track) -> Result<(), String> {
    match track.rate() {
        rate if rate < SLOWEST => Err(format!("The file says that it has only {rate} samples per second.")),
        _ => Ok(()),
    }
}

/// Works on another thread, and leaves it alone when `stop` becomes true: then this gives `None` at once, and the thread
/// ends by itself. Most analyses can't be stopped in the middle, and for a mix of 2 hours they need many seconds.
fn until<T: Send + 'static>(
    stop: &AtomicBool,
    track: &Track,
    work: impl FnOnce(&Track) -> T + Send + 'static,
) -> Option<T> {
    let track = track.another();
    let (send, answer) = sync_channel(1);
    let thread = std::thread::spawn(move || {
        let answer = work(&track);
        // Its memory must be free when the others hear of the answer.
        drop(track);
        let _ = send.send(answer);
    });
    loop {
        match answer.recv_timeout(Duration::from_millis(50)) {
            Ok(answer) => return Some(answer),
            Err(RecvTimeoutError::Timeout) if stop.load(Ordering::Relaxed) => return None,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => match thread.join() {
                Err(panic) => resume_unwind(panic),
                Ok(()) => return None,
            },
        }
    }
}

struct Simple {
    name: &'static str,
    version: u32,
    run: fn(&Track) -> Answer,
}

impl Analyser for Simple {
    fn name(&self) -> &str {
        self.name
    }

    fn version(&self) -> u32 {
        self.version
    }

    fn run(&self, track: &Track, stop: &AtomicBool) -> Result<Option<Answer>, String> {
        check(track)?;
        Ok(until(stop, track, self.run))
    }
}

struct Beats {
    model: Option<Model>,
}

impl Analyser for Beats {
    fn name(&self) -> &str {
        "beats"
    }

    fn version(&self) -> u32 {
        version(self.model.is_some())
    }

    fn run(&self, track: &Track, stop: &AtomicBool) -> Result<Option<Answer>, String> {
        check(track)?;
        let heard = match &self.model {
            None => None,
            Some(model) => match model.listen(track, stop) {
                Ok(Some(heard)) => Some(heard),
                Ok(None) => return Ok(None),
                Err(why) => return Err(format!("The AI model can't listen to this track: {why}.")),
            },
        };
        Ok(until(stop, track, move |track| found(track, heard.as_ref())))
    }
}

fn version(model: bool) -> u32 {
    if model { LISTENED + BEATS } else { BEATS }
}

/// The beats, with what the AI model heard. The same choices as in the test window (`engine/app/src/find_beats.rs`).
fn found(track: &Track, heard: Option<&Heard>) -> Answer {
    answer(match heard {
        None => find(track),
        Some(heard) => best(find_with(track, Some(heard)), || find(track)),
    })
}

/// When only the model doubts that there is a steady tempo, the lines of the finder alone stay, with a doubt.
fn best(with: Option<Found>, alone: impl FnOnce() -> Option<Found>) -> Option<Found> {
    with.or_else(|| alone().map(|alone| Found { sure: 0.0, ..alone }))
}

fn answer(found: Option<Found>) -> Answer {
    match found {
        Some(found) => Answer::Grid {
            grid: Some(Grid {
                bpm: found.bpm,
                first: found.first.max(0.0),
                bar: matches!(found.bar, Bar::Sure | Bar::Unsure),
            }),
            beats_doubt: found.sure < SURE,
            bar_doubt: found.bar != Bar::Sure,
        },
        // The finder says nothing when it isn't sure enough. So this is a doubt too.
        None => Answer::Grid { grid: None, beats_doubt: true, bar_doubt: true },
    }
}

/// The tempo and the beats, from the engine's beat finder. With the file of the AI model it also finds the first beat of
/// the bar. The error is a text for the owner.
pub fn beats(model: Option<&Path>) -> Result<Box<dyn Analyser>, String> {
    let open = |file: &Path| {
        // The file can hold anything.
        let model = catch_unwind(AssertUnwindSafe(|| Model::open(file))).unwrap_or(Err("it is damaged".into()));
        model.map_err(|why| {
            let file = file.display();
            format!("The file of the AI model can't be used: {why}. Download it again, or take it away. ({file})")
        })
    };
    Ok(Box::new(Beats { model: model.map(open).transpose()? }))
}

pub fn key() -> Box<dyn Analyser> {
    let run = |track: &Track| match library_key::find(track) {
        Some(found) => {
            // The key team has its own type. Only its two numbers cross over.
            let key = Key::new(found.key.tonic, found.key.minor);
            Answer::Key { key: Some(key), doubt: found.sure < library_key::SURE }
        }
        // There are no notes in it.
        None => Answer::Key { key: None, doubt: false },
    };
    Box::new(Simple { name: "key", version: library_key::VERSION, run })
}

pub fn wave() -> Box<dyn Analyser> {
    let run = |track: &Track| Answer::Wave(decks_wave::draw(track).to_bytes());
    Box::new(Simple { name: "wave", version: decks_wave::VERSION, run })
}

#[cfg(test)]
#[path = "analysers_tests.rs"]
mod tests;
