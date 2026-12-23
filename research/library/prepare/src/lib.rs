//! Analyses many tracks on the Mac, and keeps the corrections of the owner. The rules are in `../SPEC.md`.
#![forbid(unsafe_code)]

mod analysers;

pub use analysers::{beats, key, wave};

use deck_core::Track;
use library_types::{AudioId, Correction, Device, Field, Grid, Key, Library, What};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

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

/// The library on the Mac: one file. The stick only gets a copy.
pub struct Master {}

impl Master {
    /// Opens the file, or makes a new one. `device` is the number of this Mac.
    pub fn open(file: &Path, device: Device) -> Result<Master, Problem> {
        let _ = (file, device);
        unimplemented!()
    }

    /// Looks for music in this folder and all folders in it. It analyses nothing.
    pub fn scan(&mut self, folder: &Path) -> Result<Scan, Problem> {
        let _ = folder;
        unimplemented!()
    }

    /// Makes each answer that is missing or has an older version, on `threads` songs at once. `tell` hears how many
    /// songs are done, and how many there are. It returns soon after `stop` becomes true, and the next run goes on.
    pub fn prepare(
        &mut self,
        analysers: &[&dyn Analyser],
        threads: usize,
        stop: &AtomicBool,
        tell: &mut dyn FnMut(usize, usize),
    ) -> Result<Report, Problem> {
        let _ = (analysers, threads, stop, tell);
        unimplemented!()
    }

    pub fn forget_failures(&mut self) -> Result<(), Problem> {
        unimplemented!()
    }

    /// Writes down what the owner says.
    pub fn correct(&mut self, id: AudioId, what: What) -> Result<Correction, Problem> {
        let _ = (id, what);
        unimplemented!()
    }

    /// Takes over corrections from a stick. Returns those that were new here.
    pub fn take(&mut self, corrections: &[Correction]) -> Result<Vec<Correction>, Problem> {
        let _ = corrections;
        unimplemented!()
    }

    /// Other songs that may be the same music in another file: same artist, same title, and a length within 2 seconds.
    /// Nothing is ever copied from one to the other without the owner.
    pub fn look_alikes(&self, id: AudioId) -> Result<Vec<AudioId>, Problem> {
        let _ = id;
        unimplemented!()
    }

    /// All songs whose file is there, for a stick. The number goes up by one each time.
    pub fn library(&mut self) -> Result<Library, Problem> {
        unimplemented!()
    }

    /// The bytes of the waveform.
    pub fn wave(&self, id: AudioId) -> Result<Option<Vec<u8>>, Problem> {
        let _ = id;
        unimplemented!()
    }

    /// Every correction ever made, also those that don't count any more, oldest first.
    pub fn history(&self, id: AudioId, field: Field) -> Result<Vec<Correction>, Problem> {
        let _ = (id, field);
        unimplemented!()
    }
}

/// Who a file is, and what its tags say.
#[derive(Debug, Clone, PartialEq)]
pub struct Identity {
    pub id: AudioId,
    /// The name of the file without its ending, when there is no title.
    pub title: String,
    /// Empty when the file doesn't say.
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub seconds: f64,
}

/// Reads a whole file without decoding it.
pub fn identify(file: &Path) -> Result<Identity, String> {
    let _ = file;
    unimplemented!()
}
