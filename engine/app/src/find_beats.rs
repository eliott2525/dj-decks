//! Finds the beats of a track on a thread of its own, so that the window and the sound never wait for it.

use crate::beats_file::{self, BAR, BeatsFile};
use bar_finder::Model;
use beat_finder::{Bar, Found, Heard};
use deck_core::Track;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// How far one press moves the grid, in seconds.
pub const GRID_STEP: f64 = 0.005;

/// Below this, the window says that the owner should look at the grid.
const SURE: f64 = 0.8;

/// The file with the AI model that knows the first beat of the bar. It is looked for next to the program.
pub const MODEL: &str = "beat_this_small.onnx";

/// Where the file of the model should be.
pub fn model_file() -> PathBuf {
    let program = std::env::current_exe().unwrap_or_default();
    program.with_file_name(MODEL)
}

/// What the model said, or why there is no answer from it.
type Listened = Result<Heard, String>;

/// The search for the beats of one track. Dropping it stops the search, or throws its answer away.
#[derive(Debug)]
pub struct Search {
    answer: mpsc::Receiver<(Option<Found>, Option<String>)>,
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
    /// over the whole track. Without the file of the model it still finds the beats, only not the first one of the bar.
    pub fn start(track: Arc<Track>, model: PathBuf, bpm_text: &str, first_text: &str) -> Search {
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
            let Some(listened) = listen(&track, &model, &stopped) else { return };
            let found = beat_finder::find_with(&track, listened.as_ref().ok());
            let _ = send.send((found, listened.err()));
        };
        // If the thread can't start, the channel is closed, and `poll` says that nothing was found.
        let _ = std::thread::Builder::new().name("deck-find-beats".into()).spawn(work);
        Search { answer, stop, before: [bpm_text.into(), first_text.into()] }
    }

    /// The answer, once. `None` while the search goes on.
    pub fn poll(&self, bpm_text: &str, first_text: &str) -> Option<Answer> {
        let (found, problem) = match self.answer.try_recv() {
            Ok(found) => found,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => (None, None),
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
        let bar = problem.unwrap_or_else(|| about_bar(found.bar));
        Some(Answer::Use(beats, format!("{text}.{doubt} {bar}").trim_end().into()))
    }
}

/// Lets the model listen to the track. `None` when the search was stopped on the way.
fn listen(track: &Track, file: &Path, stop: &AtomicBool) -> Option<Listened> {
    if !file.exists() {
        return Some(Err(format!("To find the first beat of the bar, put {MODEL} next to the program.")));
    }
    let heard = Model::open(file).and_then(|model| model.listen(track, stop));
    heard.map_err(|err| format!("{MODEL} can't be used, so the first beat of the bar isn't known: {err}")).transpose()
}

/// What the owner should know about the strong lines.
fn about_bar(bar: Bar) -> String {
    match bar {
        Bar::Sure => String::new(),
        Bar::Unsure => "Not sure about the first beat of the bar: listen, and move the strong lines if needed.".into(),
        Bar::Unknown => "The first beat of the bar was not found.".into(),
        Bar::Other(beats) => format!("The bars seem to have {beats} beats. Only bars of 4 get strong lines."),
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
    BeatsFile {
        bpm: round(found.bpm),
        first: round(found.first).max(0.0),
        bar: matches!(found.bar, Bar::Sure | Bar::Unsure),
    }
}

/// The beats file of a found grid. The first line tells it from beats that the owner typed.
pub fn write_found(beats: &BeatsFile) -> String {
    format!("# Found by the deck.\n{}", beats_file::write(beats))
}

/// The same grid, a little later or earlier. The first beat is never before the start of the track.
pub fn moved(beats: BeatsFile, seconds: f64) -> BeatsFile {
    let first = beats.first + seconds;
    // A whole bar later, the strong lines stay where they are.
    let first = if first < 0.0 { first + if beats.bar { BAR } else { 1.0 } * 60.0 / beats.bpm } else { first };
    BeatsFile { first: (first * 1e6).round() / 1e6, ..beats }
}

/// The same grid, where the next beat is the first one of the bar. When nobody knew where the bars start, the first
/// beat of the grid becomes the first one of a bar.
pub fn next_bar_start(beats: BeatsFile) -> BeatsFile {
    if beats.bar { moved(beats, 60.0 / beats.bpm) } else { BeatsFile { bar: true, ..beats } }
}

/// The same first beat, with `times` as many beats. `None` when no deck could use that tempo.
pub fn times_tempo(beats: BeatsFile, times: f64) -> Option<BeatsFile> {
    let bpm = beats.bpm * times;
    (1.0..=1000.0).contains(&bpm).then_some(BeatsFile { bpm, ..beats })
}
