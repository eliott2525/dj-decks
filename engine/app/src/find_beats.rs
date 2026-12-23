//! Finds the beats of a track on a thread of its own, so that the window and the sound never wait for it.

use crate::beats_file::{BAR, BeatsFile, By};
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
pub const MODEL: &str = "beat_this.onnx";

/// Where the file of the model should be.
pub fn model_file() -> PathBuf {
    let program = std::env::current_exe().unwrap_or_default();
    program.with_file_name(MODEL)
}

/// What to do with the beats from the file of a track that was just loaded: whether to search, and the text to show.
/// Beats that the deck found without the model are searched again, once the model is there.
pub fn after_load(saved: Option<BeatsFile>, model_is_there: bool) -> (bool, String) {
    match saved {
        None => (true, "Finding the beats...".into()),
        Some(beats) if beats.by == By::Deck && model_is_there => {
            (true, "These beats are from last time. Listening for the first beat of the bar...".into())
        }
        Some(beats) if beats.by == By::Deck => {
            (false, format!("{} {}", doubts(&beats), no_model()).trim_start().into())
        }
        Some(beats) => (false, doubts(&beats)),
    }
}

fn no_model() -> String {
    format!("To find the first beat of the bar, put {MODEL} next to the program.")
}

/// What the model said, or why there is no answer from it.
pub type Listened = Result<Heard, String>;

/// What the thread of a search sends back.
#[derive(Debug)]
enum Step {
    /// The beats, while the model still listens for the first one of the bar.
    Early(Found),
    /// The last answer, and why the model could not help.
    Last(Option<Found>, Option<String>),
}

/// The search for the beats of one track. Dropping it stops the search, or throws its answer away.
#[derive(Debug)]
pub struct Search {
    answer: mpsc::Receiver<Step>,
    stop: Arc<AtomicBool>,
    /// What we expect in the text fields. When the owner changes them meanwhile, their text stays.
    fields: [String; 2],
    /// The beats that the window shows until the last answer.
    early: Option<BeatsFile>,
}

/// What the window does with an answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// Use these beats already, and show the text, but don't save them: another answer comes.
    Early(BeatsFile, String),
    /// Use these beats, save them, and show the text.
    Use(BeatsFile, String),
    /// Leave the text fields alone, and show the text.
    Keep(String),
}

impl Search {
    /// Starts looking. The track may still be decoding: the search waits for its end, because the tempo must be right
    /// over the whole track. The beats come after a second. The first one of the bar takes longer, and needs the file
    /// of the model.
    pub fn start(track: Arc<Track>, model: PathBuf, bpm_text: &str, first_text: &str) -> Search {
        let listener = if model.exists() {
            Ok(move |track: &Track, stop: &AtomicBool| listen(track, &model, stop))
        } else {
            Err(no_model())
        };
        Search::with(track, listener, bpm_text, first_text)
    }

    /// The same with any listener, or with the reason why there is none. A listener gives `None` when it was stopped.
    pub fn with<L>(track: Arc<Track>, listener: Result<L, String>, bpm_text: &str, first_text: &str) -> Search
    where
        L: FnOnce(&Track, &AtomicBool) -> Option<Listened> + Send + 'static,
    {
        let (send, answer) = mpsc::sync_channel(2);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let work = move || {
            while track.len().is_none() {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let alone = beat_finder::find(&track);
            let last = match listener {
                Err(why) => Step::Last(alone, Some(why)),
                Ok(listen) => {
                    if let Some(found) = alone {
                        let _ = send.send(Step::Early(found));
                    }
                    match listen(&track, &stopped) {
                        None => return,
                        Some(Err(why)) => Step::Last(alone, Some(why)),
                        Some(Ok(heard)) => {
                            // When only the model doubts that there is a steady tempo, the lines stay, with a doubt.
                            let doubtful = alone.map(|found| Found { sure: 0.0, ..found });
                            Step::Last(beat_finder::find_with(&track, Some(&heard)).or(doubtful), None)
                        }
                    }
                }
            };
            let _ = send.send(last);
        };
        // If the thread can't start, the channel is closed, and `poll` says that nothing was found.
        let _ = std::thread::Builder::new().name("deck-find-beats".into()).spawn(work);
        Search { answer, stop, fields: [bpm_text.into(), first_text.into()], early: None }
    }

    /// The window already shows these beats, from the file of the track. They stay until the last answer.
    pub fn instead_of(mut self, saved: Option<BeatsFile>) -> Search {
        self.early = saved;
        self
    }

    /// The next answer. `None` while the search goes on. After [`Answer::Use`] and [`Answer::Keep`], it is over.
    pub fn poll(&mut self, bpm_text: &str, first_text: &str) -> Option<Answer> {
        let typed = self.fields != [bpm_text, first_text];
        let (found, problem) = match self.answer.try_recv() {
            Ok(Step::Early(found)) => {
                if typed || self.early.is_some() {
                    return None;
                }
                let beats = rounded(found, By::Deck);
                self.fields = fields(&beats);
                self.early = Some(beats);
                let text = format!("Found {:.2} BPM. Still listening for the first beat of the bar...", beats.bpm);
                return Some(Answer::Early(beats, text));
            }
            Ok(Step::Last(found, problem)) => (found, problem),
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => (None, Some("The search stopped because of an error.".into())),
        };
        // The file must say that the model has listened, or the next load would search again.
        let by = if problem.is_none() { By::DeckAndModel } else { By::Deck };
        let Some(found) = found else {
            let Some(old) = self.early.filter(|_| !typed) else {
                return Some(Answer::Keep(format!("No steady tempo found. {BY_HAND}")));
            };
            let old = BeatsFile { doubt_beats: true, by, ..old };
            let why = problem.unwrap_or_else(|| "No steady tempo found, so the lines stay where they were.".into());
            return Some(Answer::Use(old, format!("{why} {}", doubts(&old))));
        };
        let beats = rounded(found, by);
        let text = format!("Found {:.2} BPM", beats.bpm);
        if typed {
            return Some(Answer::Keep(format!("{text}, but kept what you typed.")));
        }
        let moved = self.early.is_some_and(|early| !same_lines(&early, &beats));
        let moved = if moved { "After listening to the whole track, the lines moved to a better place." } else { "" };
        let bar = problem.unwrap_or_else(|| about_bar(found.bar));
        let parts = [format!("{text}."), moved.into(), doubts(&beats), bar];
        let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        Some(Answer::Use(beats, parts.join(" ")))
    }
}

/// What to do when the deck finds nothing.
pub const BY_HAND: &str = "You can do it by hand: type the BPM (beats per minute) and, next to \"First beat\", the \
                           time of one beat in seconds. Then press \"Save beats\".";

/// The text fields for these beats: the tempo, and the time of the first beat.
pub fn fields(beats: &BeatsFile) -> [String; 2] {
    [beats.bpm.to_string(), beats.first.to_string()]
}

/// Whether two answers for one track put the lines in the same places, for the eye.
fn same_lines(a: &BeatsFile, b: &BeatsFile) -> bool {
    let gap = 60.0 / a.bpm;
    let off = (a.first - b.first).rem_euclid(gap);
    (a.bpm / b.bpm - 1.0).abs() < 1e-4 && off.min(gap - off) < 0.005
}

/// What the owner should check. Empty when there is no doubt.
pub fn doubts(beats: &BeatsFile) -> String {
    let what = match (beats.doubt_beats, beats.doubt_bar) {
        (false, false) => return String::new(),
        (true, false) => "the lines are on the drum hits",
        (false, true) => "the strong lines are on the first beat of each bar",
        (true, true) => "the lines are on the drum hits, and the strong ones on the first beat of each bar",
    };
    format!("Not sure: check that {what}. If they are, press \"Save beats\".")
}

/// Lets the model listen to the track. `None` when the search was stopped on the way.
fn listen(track: &Track, file: &Path, stop: &AtomicBool) -> Option<Listened> {
    let heard = Model::open(file).and_then(|model| model.listen(track, stop));
    heard.map_err(|err| format!("{MODEL} can't be used, so the first beat of the bar isn't known: {err}")).transpose()
}

/// Why there are no strong lines.
fn about_bar(bar: Bar) -> String {
    match bar {
        Bar::Sure | Bar::Unsure => String::new(),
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
fn rounded(found: Found, by: By) -> BeatsFile {
    let round = |x: f64| (x * 10_000.0).round() / 10_000.0;
    BeatsFile {
        bpm: round(found.bpm),
        first: round(found.first).max(0.0),
        bar: matches!(found.bar, Bar::Sure | Bar::Unsure),
        doubt_beats: found.sure < SURE,
        doubt_bar: found.bar == Bar::Unsure,
        by,
    }
}

fn shifted(beats: BeatsFile, seconds: f64) -> BeatsFile {
    let first = beats.first + seconds;
    // A whole bar later, the strong lines stay where they are.
    let first = if first < 0.0 { first + if beats.bar { BAR } else { 1.0 } * 60.0 / beats.bpm } else { first };
    BeatsFile { first: (first * 1e6).round() / 1e6, ..beats }
}

/// The same grid, a little later or earlier. The first beat is never before the start of the track. Whoever moves the
/// lines has looked at them, so there is no doubt about them any more.
pub fn moved(beats: BeatsFile, seconds: f64) -> BeatsFile {
    BeatsFile { doubt_beats: false, by: By::Owner, ..shifted(beats, seconds) }
}

/// The same grid, where the next beat is the first one of the bar. When nobody knew where the bars start, the first
/// beat of the grid becomes the first one of a bar.
pub fn next_bar_start(beats: BeatsFile) -> BeatsFile {
    let beats = if beats.bar { shifted(beats, 60.0 / beats.bpm) } else { beats };
    BeatsFile { bar: true, doubt_bar: false, by: By::Owner, ..beats }
}

/// The same first beat, with `times` as many beats. `None` when no deck could use that tempo.
pub fn times_tempo(beats: BeatsFile, times: f64) -> Option<BeatsFile> {
    let bpm = beats.bpm * times;
    (1.0..=1000.0).contains(&bpm).then_some(BeatsFile { bpm, doubt_beats: false, by: By::Owner, ..beats })
}
