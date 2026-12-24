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
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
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
/// ends by itself. Most analyses can't be stopped in the middle, and for a mix of 2 hours they need many seconds. One
/// that can be stopped looks at what `work` gets, which becomes true then.
fn until<T: Send + 'static>(
    stop: &AtomicBool,
    track: &Track,
    work: impl FnOnce(&Track, &AtomicBool) -> T + Send + 'static,
) -> Option<T> {
    let track = track.another();
    let (send, answer) = sync_channel(1);
    let left = Arc::new(AtomicBool::new(false));
    let alone = left.clone();
    let thread = std::thread::spawn(move || {
        let answer = work(&track, &alone);
        // Its memory must be free when the others hear of the answer.
        drop(track);
        let _ = send.send(answer);
    });
    loop {
        match answer.recv_timeout(Duration::from_millis(50)) {
            Ok(answer) => return Some(answer),
            Err(RecvTimeoutError::Timeout) if stop.load(Ordering::Relaxed) => {
                left.store(true, Ordering::Relaxed);
                return None;
            }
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
        let run = self.run;
        Ok(until(stop, track, move |track, _| run(track)))
    }
}

struct Beats {
    model: Option<Arc<Model>>,
    turns: Arc<Turns>,
}

/// So many songs at once can be with the AI model. They share its threads, so more of them would only need more memory:
/// about 150 MB each.
struct Turns {
    free: Mutex<usize>,
    changed: Condvar,
}

/// One turn. It ends when this is dropped, also after a panic.
struct Turn(Arc<Turns>);

impl Turns {
    fn lock(&self) -> MutexGuard<'_, usize> {
        self.free.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for a turn. `None` when `stop` became true first.
    fn take(self: Arc<Turns>, stop: &AtomicBool) -> Option<Turn> {
        let mut free = self.lock();
        while *free == 0 {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            free = self.changed.wait_timeout(free, Duration::from_millis(50)).unwrap_or_else(PoisonError::into_inner).0;
        }
        *free -= 1;
        drop(free);
        Some(Turn(self))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *self.0.lock() += 1;
        self.0.changed.notify_one();
    }
}

impl Analyser for Beats {
    fn name(&self) -> &str {
        "beats"
    }

    fn version(&self) -> u32 {
        beats_version(self.model.is_some())
    }

    fn run(&self, track: &Track, stop: &AtomicBool) -> Result<Option<Answer>, String> {
        check(track)?;
        let (model, turns) = (self.model.clone(), self.turns.clone());
        let work = move |track: &Track, stop: &AtomicBool| {
            let listen = |model: Arc<Model>| {
                let Some(_turn) = turns.take(stop) else { return Ok(None) };
                model.listen(track, stop)
            };
            let heard = model.map(listen).transpose();
            match heard.map_err(|why| format!("The AI model can't listen to this track: {why}."))? {
                // It was stopped.
                Some(None) => Ok(None),
                heard => Ok(Some(found(track, heard.flatten().as_ref()))),
            }
        };
        until(stop, track, work).unwrap_or(Ok(None))
    }
}

/// The version of [`beats`], with the AI model or without it.
pub fn beats_version(model: bool) -> u32 {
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
/// the bar, and then so many threads work on the model, for all songs together. The error is a text for the owner.
pub fn beats(model: Option<&Path>, threads: usize) -> Result<Box<dyn Analyser>, String> {
    let open = |file: &Path| {
        // The file can hold anything.
        let model =
            catch_unwind(AssertUnwindSafe(|| Model::open_with(file, threads))).unwrap_or(Err("it is damaged".into()));
        model.map_err(|why| {
            let file = file.display();
            format!("The file of the AI model can't be used: {why}. Download it again, or take it away. ({file})")
        })
    };
    let turns = Arc::new(Turns { free: Mutex::new(threads.div_ceil(4).max(1)), changed: Condvar::new() });
    Ok(Box::new(Beats { model: model.map(open).transpose()?.map(Arc::new), turns }))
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
