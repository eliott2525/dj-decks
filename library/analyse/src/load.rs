//! Unpacks a song, and makes sure that the sound is all of that song.
//!
//! The decoder says that a file stops too early, or that a piece is damaged. That can be the file, and then it is so
//! each time. It can also be a disk that failed for a moment, and then answers for half a track would stay for good.
//! The two are told apart like this:
//!
//! 1. After the unpacking, [`identify`] reads every byte of the file. It gives an error when the disk fails anywhere,
//!    another id when a piece is missing, and the length that the packed sound has.
//! 2. When the decoder noticed anything, or when its track is shorter than that length, the file is unpacked once more.
//!    Only when both say exactly the same is it the file. Otherwise the song waits for the next run.

use crate::batch::{Halt, Place, bytes};
use crate::{Job, identify};
use deck_core::Track;
use deck_decode::Outcome;
use decks_types::Damage;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// A packet is longer than this in every kind of file, so a missing one is noticed. In seconds.
const SHORTER: f64 = 0.005;

pub(crate) enum Loaded {
    Track(Arc<Track>, Damage),
    /// The decoder can't read it, and won't the next time.
    Broken(String),
    NotNow(String),
    Stopped,
}

/// What came out of one file, the first time that it was unpacked.
pub(crate) enum Unpacked {
    Track(Arc<Track>, Outcome),
    Broken(String),
    /// The disk says no.
    Unreadable(String),
    Stopped,
}

/// Unpacks a file that should have this many seconds.
pub(crate) type Unpack<'a> = dyn Fn(&Path, f64, &mut Place, &Halt) -> Unpacked + Sync + 'a;

/// What must be the same twice.
#[derive(PartialEq)]
enum Same {
    Track(u32, Option<u64>, Outcome),
    Broken(String),
    Nothing,
}

impl Unpacked {
    fn same(&self) -> Same {
        match self {
            Unpacked::Track(track, outcome) => Same::Track(track.rate(), track.len(), outcome.clone()),
            Unpacked::Broken(why) => Same::Broken(why.clone()),
            Unpacked::Unreadable(_) | Unpacked::Stopped => Same::Nothing,
        }
    }

    /// The decoder noticed nothing, and the track is as long as the packed sound.
    fn perfect(&self, seconds: f64) -> bool {
        match self {
            Unpacked::Track(track, outcome) => {
                let length = track.len().unwrap_or(0) as f64 / f64::from(track.rate());
                *outcome == Outcome::default() && length > seconds - SHORTER
            }
            _ => false,
        }
    }
}

/// Unpacks the first file that still holds this song.
pub(crate) fn load(job: &Job, unpack: &Unpack, place: &mut Place, halt: &Halt) -> Loaded {
    let mut why = "The file is gone, or holds other music now. Look through the folder again.".to_string();
    for file in &job.files {
        let Some(before) = stamp(file) else { continue };
        let mut unpacked = unpack(file, job.seconds, place, halt);
        match &unpacked {
            Unpacked::Stopped => return Loaded::Stopped,
            Unpacked::Unreadable(reason) => {
                why = reason.clone();
                continue;
            }
            _ => {}
        }
        // Somebody may have replaced the file since the last look, or while we read it. Its answers would belong to
        // another song, and nobody would ever notice.
        let seconds = match identify(file) {
            Ok(now) if now.id == job.id && stamp(file) == Some(before) => now.seconds,
            Ok(_) => continue,
            Err(reason) => {
                why = reason;
                continue;
            }
        };
        if !unpacked.perfect(seconds) {
            let first = unpacked.same();
            // One of them is enough for the memory.
            drop(unpacked);
            unpacked = unpack(file, job.seconds, place, halt);
            if matches!(unpacked, Unpacked::Stopped) {
                return Loaded::Stopped;
            }
            if unpacked.same() != first || stamp(file) != Some(before) {
                why = "The disk didn't give the whole file. Check that it is connected, and try again.".into();
                continue;
            }
        }
        match unpacked {
            Unpacked::Track(track, outcome) => {
                let silent = outcome.damaged as f64 / f64::from(track.rate());
                return Loaded::Track(track, Damage { silent, cut: outcome.cut });
            }
            Unpacked::Broken(reason) => return Loaded::Broken(reason),
            Unpacked::Unreadable(reason) => why = reason,
            Unpacked::Stopped => return Loaded::Stopped,
        }
    }
    Loaded::NotNow(why)
}

/// Unpacks a file with the engine's decoder.
pub(crate) fn unpack(file: &Path, seconds: f64, place: &mut Place, halt: &Halt) -> Unpacked {
    let decoding = loop {
        let decoding = match deck_decode::open(file) {
            Ok(decoding) => decoding,
            Err(deck_decode::Problem::Unreadable(why)) => {
                return Unpacked::Unreadable(format!("This file can't be read: {why}."));
            }
            Err(problem) => return Unpacked::Broken(format!("The sound can't be unpacked: {problem}.")),
        };
        // A file with 96,000 frames per second needs twice as much as the others.
        let bytes = bytes(seconds, decoding.track.rate().into());
        if place.has(bytes) {
            break decoding;
        }
        // Dropping it stops the decoder.
        drop(decoding);
        if !place.wait_for(bytes, halt) {
            return Unpacked::Stopped;
        }
    };
    while decoding.outcome().is_none() {
        if halt.now() {
            return Unpacked::Stopped;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let (track, outcome) = decoding.wait();
    Unpacked::Track(track, outcome)
}

/// When all of these are the same, nobody has written into the file: the disk, the place on it, the size, and the time
/// of the last change.
fn stamp(file: &Path) -> Option<[i64; 5]> {
    let about = std::fs::metadata(file).ok()?;
    Some([about.dev() as i64, about.ino() as i64, about.size() as i64, about.mtime(), about.mtime_nsec()])
}
