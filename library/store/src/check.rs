//! Reads everything on a stick again: rule S7.

use crate::{Problem, Read, corrections, disk, music, read, wave};
use decks_types::{AudioId, Song};
use decks_wave::Wave;
use std::fmt;
use std::fs::File;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// What is wrong with a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrong {
    Missing,
    /// It has this many bytes, and should have another number.
    Length(u64),
    /// The length is right, and the content isn't.
    Changed,
    Unreadable(String),
}

impl fmt::Display for Wrong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Wrong::Missing => f.write_str("It isn't there."),
            Wrong::Length(length) => write!(f, "It has the wrong length: {length} bytes."),
            Wrong::Changed => f.write_str("It is damaged."),
            Wrong::Unreadable(why) => write!(f, "It can't be read: {why}."),
        }
    }
}

/// What [`check`] found.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    /// The library itself. Compare its number with the one that the Mac wrote last on this stick.
    pub read: Read,
    /// Songs whose music isn't right. The next [`fill`](crate::fill) sees missing files and wrong lengths by itself. To
    /// repair changed ones too, give [`Checked::wrong`] to [`fill_again`](crate::fill_again).
    pub music: Vec<(AudioId, Wrong)>,
    /// Waveforms that are there and aren't right. A player can go on without them.
    pub waves: Vec<(AudioId, Wrong)>,
    /// Songs that have no waveform on the stick. Perhaps the Mac had none for them.
    pub without_wave: Vec<AudioId>,
    /// Corrections that can't be read any more.
    pub lost_corrections: usize,
    /// `stop` became true, so not everything was looked at.
    pub stopped: bool,
}

impl Checked {
    /// Everything that was looked at is right. Songs without a waveform don't count.
    pub fn is_good(&self) -> bool {
        !self.read.older && self.music.is_empty() && self.waves.is_empty() && self.lost_corrections == 0
    }

    /// The songs that need a repair.
    pub fn wrong(&self) -> Vec<AudioId> {
        self.music.iter().chain(&self.waves).map(|(id, _)| *id).collect()
    }
}

/// Reads the library, and looks at the music and the waveform of each song. With `deep`, it reads all of the music too
/// and compares the checksums. `tell` gets the number of songs that are done, and of all songs. It never writes.
pub fn check(
    top: &Path,
    deep: bool,
    stop: &AtomicBool,
    tell: &mut dyn FnMut(usize, usize),
) -> Result<Checked, Problem> {
    let mut checked = Checked {
        read: read(top)?,
        music: Vec::new(),
        waves: Vec::new(),
        without_wave: Vec::new(),
        lost_corrections: corrections::read(top)?.damaged,
        stopped: false,
    };
    let count = checked.read.library.songs.len();
    for (done, song) in checked.read.library.songs.iter().enumerate() {
        tell(done, count);
        let wrong = music_is_wrong(top, song, deep, stop);
        if stop.load(Ordering::Relaxed) {
            checked.stopped = true;
            return Ok(checked);
        }
        if let Some(wrong) = wrong {
            // A file that can't be read, or the whole stick is gone.
            disk::folder(top)?;
            checked.music.push((song.id, wrong));
        }
        match wave(top, song.id) {
            Ok(None) => checked.without_wave.push(song.id),
            Ok(Some(bytes)) if Wave::from_bytes(&bytes).is_err() => checked.waves.push((song.id, Wrong::Changed)),
            Ok(Some(_)) => {}
            Err(problem) => {
                disk::folder(top)?;
                checked.waves.push((song.id, Wrong::Unreadable(problem.to_string())));
            }
        }
    }
    tell(count, count);
    Ok(checked)
}

fn music_is_wrong(top: &Path, song: &Song, deep: bool, stop: &AtomicBool) -> Option<Wrong> {
    let unreadable = |err: std::io::Error| match err.kind() {
        ErrorKind::NotFound => Wrong::Missing,
        _ => Wrong::Unreadable(err.to_string()),
    };
    let path = music(top, song);
    match std::fs::metadata(&path) {
        Err(err) => return Some(unreadable(err)),
        Ok(about) if !about.is_file() => return Some(Wrong::Unreadable("it is no file".into())),
        Ok(about) if about.len() != song.size => return Some(Wrong::Length(about.len())),
        Ok(_) if !deep => return None,
        Ok(_) => {}
    }
    match sum_of(&path, stop) {
        Err(err) => Some(unreadable(err)),
        Ok(sum) => sum.is_some_and(|sum| sum != song.sum).then_some(Wrong::Changed),
    }
}

/// The checksum of a file. `None` when `stop` became true.
pub fn sum_of(path: &Path, stop: &AtomicBool) -> std::io::Result<Option<[u8; 16]>> {
    let mut sum = blake3::Hasher::new();
    let whole = disk::pieces(&mut File::open(path)?, &mut |piece| {
        sum.update(piece);
        !stop.load(Ordering::Relaxed)
    })?;
    Ok(whole.then(|| disk::short(&sum)))
}
