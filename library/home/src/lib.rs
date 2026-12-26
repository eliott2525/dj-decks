//! The library on the Mac: what programs found, what the owner said, playlists, sticks and backups. The rules are in
//! `../SPEC.md`.
#![forbid(unsafe_code)]

mod backup;
mod busy;
mod corrections;
mod home;
mod lists;
mod missing;
mod playlists;
mod prepare;
mod restore;
mod scan;
mod waves;

pub use busy::Busy;
pub use lists::{Kind, List};
pub use playlists::{Edit, Item, ListId, OwnList};

use busy::Lock;
use decks_types::{AudioId, Damage, Device, Heads, Library, Shown, Song};
use rusqlite::Connection;
use std::cell::RefCell;
use std::fmt;
use std::path::PathBuf;
use std::sync::Weak;

/// The library on the Mac. Several can be open at once, also in several programs.
#[derive(Debug)]
pub struct Home {
    folder: PathBuf,
    db: Connection,
    /// The disk and the place on it of the file that `db` has open.
    file: (u64, u64),
    /// `None` when that file is damaged and another program is working. The next run repairs it.
    waves: Option<Connection>,
    device: Device,
    decoder: u32,
    /// The day of which we know that it has a backup.
    backed_up: Option<u32>,
    busy: RefCell<Weak<Lock>>,
}

/// The text is for the owner, in plain English.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem(pub String);

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Problem {}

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
    /// Lines of M3U files that lead to no song: the M3U file, and the line.
    pub missing: Vec<(PathBuf, String)>,
    /// `stop` became true before every file was read. What was read is kept, and the next look goes on.
    pub stopped: bool,
    /// The library isn't the same as before.
    pub changed: bool,
}

/// How a run of the analyses went.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    /// Answers that are new, by song and name of the analyser.
    pub done: Vec<(AudioId, String)>,
    /// Answers that were there already.
    pub kept: usize,
    /// What went wrong. It isn't tried again until the version of the analyser changes, or `forget_failures`.
    pub failed: Vec<(AudioId, String, String)>,
    /// Songs whose file was gone or changed. The next run tries them again.
    pub not_now: Vec<(AudioId, String)>,
    /// Songs with damage that the decoder noticed in this run.
    pub damaged: Vec<(AudioId, Damage)>,
    /// `stop` became true before everything was done.
    pub stopped: bool,
}

/// How far a run is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step<'a> {
    /// Songs that need nothing any more, of all that are there.
    pub done: usize,
    pub all: usize,
    /// The song that was finished now, and its name for the owner. The first step of a run has none.
    pub song: Option<AudioId>,
    pub name: &'a str,
}

/// One song as the owner sees it on the Mac.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// `place`, `size` and `sum` are empty: they belong to a stick.
    pub song: Song,
    pub shown: Shown,
    /// Its files that are there, the first one found first. Empty when the song is gone.
    pub files: Vec<PathBuf>,
    /// Names of analysers that have no answer for it, and why, when we know.
    pub missing: Vec<(String, Option<String>)>,
    /// The newest version of the beat finder that has answered or failed. 0 when none has tried it. Below
    /// `decks_analyse::beats_version(true)`, the AI model hasn't listened to it yet.
    pub beats_version: u32,
}

/// What a stick should get.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Pack {
    /// Without `stick`, `number`, and `place`, `size` and `sum` of the songs.
    pub library: Library,
    /// The music file of each song, in the order of the songs.
    pub files: Vec<PathBuf>,
    /// Songs that were there at the last look, but whose files are gone or hold other music now. They aren't in the
    /// library above. Look through the folders again.
    pub left_out: Vec<AudioId>,
    /// Those of them that were in a folder that isn't there now: perhaps its disk isn't connected.
    pub away: Vec<AudioId>,
}

/// What came of going back to a backup.
#[derive(Debug)]
pub struct Restored {
    pub home: Home,
    /// Corrections of the library from before that nobody can read any more, and that the backup doesn't have either.
    /// `None` when so much is damaged or gone that nobody can count them.
    pub lost: Option<usize>,
    /// The same for the playlists that the owner made. Those of the backup are there.
    pub lost_lists: Option<usize>,
}

/// Two devices said different things about a song.
#[derive(Debug, Clone, PartialEq)]
pub struct Disagreement {
    pub id: AudioId,
    pub title: String,
    pub artist: String,
    pub heads: Heads,
}
