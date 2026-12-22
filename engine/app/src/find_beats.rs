//! Finds the beats of a track on a thread of its own, so that the window and the sound never wait for it.

use crate::beats_file::{self, BeatsFile};
use beat_finder::Found;
use deck_core::Track;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// How far one press moves the grid, in seconds.
pub const GRID_STEP: f64 = 0.005;

/// Below this, the window says that the owner should look at the grid.
const SURE: f64 = 0.8;

/// The search for the beats of one track. Dropping it stops the search, or throws its answer away.
#[derive(Debug)]
pub struct Search {
    answer: mpsc::Receiver<Option<Found>>,
    stop: Arc<AtomicBool>,
    /// What was in the text fields at the start. When the owner changes them meanwhile, their text stays.
    before: [String; 2],
}

/// What the window does with an answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// Use these beats, and show the text.
    Use(BeatsFile, String),
    /// Leave the text fields alone, and show the text.
    Keep(String),
}

impl Search {
    /// Starts looking. The track may still be decoding: the search waits for its end, because the tempo must be right
    /// over the whole track.
    pub fn start(track: Arc<Track>, bpm_text: &str, first_text: &str) -> Search {
        let (send, answer) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let work = move || {
            while track.len().is_none() {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = send.send(beat_finder::find(&track));
        };
        // If the thread can't start, the channel is closed, and `poll` says that nothing was found.
        let _ = std::thread::Builder::new().name("deck-find-beats".into()).spawn(work);
        Search { answer, stop, before: [bpm_text.into(), first_text.into()] }
    }

    /// The answer, once. `None` while the search goes on.
    pub fn poll(&self, bpm_text: &str, first_text: &str) -> Option<Answer> {
        let found = match self.answer.try_recv() {
            Ok(found) => found,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => None,
        };
        let Some(found) = found else {
            return Some(Answer::Keep("No steady tempo found, type it in.".into()));
        };
        let beats = rounded(found);
        let text = format!("Found {:.2} BPM", beats.bpm);
        if self.before != [bpm_text, first_text] {
            return Some(Answer::Keep(format!("{text}, but kept what you typed.")));
        }
        let doubt = if found.sure < SURE { " Not sure: check that the lines are on the kicks." } else { "" };
        Some(Answer::Use(beats, format!("{text}.{doubt}")))
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Short enough to read in the text fields. After 7 minutes, the last beat has moved by less than 0.3 ms.
fn rounded(found: Found) -> BeatsFile {
    let round = |x: f64| (x * 10_000.0).round() / 10_000.0;
    BeatsFile { bpm: round(found.bpm), first: round(found.first).max(0.0) }
}

/// The beats file of a found grid. The first line tells it from beats that the owner typed.
pub fn write_found(beats: &BeatsFile) -> String {
    format!("# Found by the deck.\n{}", beats_file::write(beats))
}

/// The same grid, a little later or earlier. The first beat is never before the start of the track.
pub fn moved(beats: BeatsFile, seconds: f64) -> BeatsFile {
    let first = beats.first + seconds;
    let first = if first < 0.0 { first + 60.0 / beats.bpm } else { first };
    BeatsFile { first: (first * 1e6).round() / 1e6, ..beats }
}

/// The same first beat, with `times` as many beats. `None` when no deck could use that tempo.
pub fn times_tempo(beats: BeatsFile, times: f64) -> Option<BeatsFile> {
    let bpm = beats.bpm * times;
    (1.0..=1000.0).contains(&bpm).then_some(BeatsFile { bpm, ..beats })
}
