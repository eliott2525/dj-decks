//! Finds out who a file is ([`identify`]), and its beats, key and waveform ([`run`]). It keeps nothing: the caller hears
//! of each answer, and saves it. The rules are in `../SPEC.md`, "Who a song is" and "The analysis".
#![forbid(unsafe_code)]

mod analysers;
mod batch;
mod identity;
mod load;

pub use analysers::{MODEL, beats, beats_version, key, wave};
pub use batch::{run, run_at};
pub use identity::{Identity, identify};

use deck_core::Track;
use decks_types::{AudioId, Damage, Grid, Key};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

/// The number of our decoder. It goes up when the first frame of any file can move (rule C8).
pub const DECODER: u32 = 1;

/// The endings of the files that the decoder can read, in small letters.
pub const MUSIC: [&str; 9] = ["mp3", "m4a", "mp4", "aac", "flac", "wav", "wave", "aif", "aiff"];

/// What one analysis can find out.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Grid {
        grid: Option<Grid>,
        /// The beats may be wrong.
        beats_doubt: bool,
        /// The first beat of the bar may be wrong, or isn't known.
        bar_doubt: bool,
    },
    Key {
        key: Option<Key>,
        doubt: bool,
    },
    /// The bytes of a `decks_wave::Wave`.
    Wave(Vec<u8>),
}

/// One kind of analysis.
pub trait Analyser: Sync {
    /// "beats", "key" or "wave". There is one answer for each song and name.
    fn name(&self) -> &str;
    /// Goes up when the answers can change. Answers of an older version are made again.
    fn version(&self) -> u32;
    /// `Err` when it can't work with this track. It may also panic. `Ok(None)` when `stop` became true on the way: a
    /// slow one looks at it at least once a second.
    fn run(&self, track: &Track, stop: &AtomicBool) -> Result<Option<Answer>, String>;
}

/// One song with missing answers.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub id: AudioId,
    /// All files that should hold this song.
    pub files: Vec<PathBuf>,
    /// Its length, to know how much memory it needs.
    pub seconds: f64,
    /// Places in the list of analysers.
    pub missing: Vec<usize>,
    /// Nothing else runs while this song is worked on. For one that was in progress when the program died.
    pub alone: bool,
}

/// What [`run_at`] asks again and again while it works, because the answer can change on the way.
pub struct Pace<'a> {
    /// So many songs may be worked on now. At least one always is. When it goes down, a song waits after the analysis
    /// that it is in.
    pub songs: &'a (dyn Fn() -> usize + Sync),
    /// These songs begin before the others.
    pub first: &'a (dyn Fn() -> Vec<AudioId> + Sync),
}

/// What [`run`] tells its caller, always on the thread that called it. An `Err` from the caller stops everything.
#[derive(Debug, Clone, PartialEq)]
pub enum News {
    /// A song begins. Its sound is only touched after the caller has answered.
    Begun(AudioId),
    /// The whole file was unpacked, and this is what the decoder noticed. Comes before its answers.
    Unpacked(AudioId, Damage),
    /// An answer of the analyser at this place, or why there is none. It counts until the analyser or the decoder
    /// changes.
    Answer(AudioId, usize, Result<Answer, String>),
    /// The file is gone, can't be read now, or is another one now. The next run tries again.
    NotNow(AudioId, String),
    /// Nothing more comes about this song: it is finished, or it was stopped (`false`).
    Ended(AudioId, bool),
}
