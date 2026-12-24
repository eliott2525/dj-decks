//! Analyses many tracks on the Mac, and keeps the corrections of the owner. The rules are in `../SPEC.md`.
#![forbid(unsafe_code)]

mod analysers;
mod batch;
mod identity;
mod master;
mod scan;

pub use analysers::{beats, key, wave};
pub use identity::{Identity, identify};
pub use master::Master;

use deck_core::Track;
use library_types::{AudioId, Grid, Key};
use std::path::PathBuf;

/// The number of our decoder. It goes up when the first frame of any file can move (rule 25a).
pub const DECODER: u32 = 1;

/// The text is for the owner, in plain English.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem(pub String);

/// What one analysis can find out.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Grid {
        grid: Option<Grid>,
        doubt: bool,
    },
    Key {
        key: Option<Key>,
        doubt: bool,
    },
    /// The bytes of a `library_wave::Wave`.
    Wave(Vec<u8>),
}

/// One kind of analysis.
pub trait Analyser: Sync {
    /// "beats", "key" or "wave". There is one answer for each song and name.
    fn name(&self) -> &str;
    /// Goes up when the answers can change. Answers of an older version are made again.
    fn version(&self) -> u32;
    /// `Err` when it can't work with this track. It may also panic.
    fn run(&self, track: &Track) -> Result<Answer, String>;
}

/// What looking through a folder found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Scan {
    /// Songs that were not known before.
    pub new: Vec<AudioId>,
    /// Songs that are known, but have moved or have another name.
    pub moved: Vec<AudioId>,
    /// Known songs whose file is gone. Their answers and corrections stay.
    pub gone: Vec<AudioId>,
    /// Files that aren't music, or can't be read, and why. Files without a known music ending are not listed.
    pub unreadable: Vec<(PathBuf, String)>,
}

/// How a run went.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    /// Answers that are new, by song and name of the analyser.
    pub done: Vec<(AudioId, String)>,
    /// Answers that were there already.
    pub kept: usize,
    /// What went wrong. It isn't tried again until the version of the analyser changes, or [`Master::forget_failures`].
    pub failed: Vec<(AudioId, String, String)>,
    /// `stop` became true before everything was done.
    pub stopped: bool,
}
