//! The few things that we read from a disk. All writing goes through [`Ready`](decks_stick::Ready).

use crate::Problem;
use decks_stick::FOLDER;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

/// The end of every message about files that another version of this program wrote.
pub const NEWER: &str = "This stick was written by a newer version of this program. Please update this one. \
                         Nothing was changed on the stick.";

impl From<decks_stick::Problem> for Problem {
    fn from(problem: decks_stick::Problem) -> Problem {
        Problem::Stick(problem.0)
    }
}

pub fn unread(err: impl std::fmt::Display) -> Problem {
    Problem::Stick(format!("The stick can't be read: {err}."))
}

/// Our folder on this stick, or `None` when it has none.
pub fn folder(top: &Path) -> Result<Option<PathBuf>, Problem> {
    let there = |path: &Path| match std::fs::metadata(path) {
        Ok(data) if data.is_dir() => Ok(true),
        Ok(_) => Err(Problem::Stick(format!("{} is no folder.", path.display()))),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(err) => Err(unread(err)),
    };
    if !there(top)? {
        return Err(Problem::Stick("The stick isn't there.".into()));
    }
    let folder = top.join(FOLDER);
    Ok(there(&folder)?.then_some(folder))
}

/// The first bytes of a file, at most `most`, and its length. `None` when there is no such file.
pub fn start_of(path: &Path, most: usize) -> std::io::Result<Option<(Vec<u8>, u64)>> {
    let file = match File::open(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        file => file?,
    };
    let length = file.metadata()?.len();
    let mut start = Vec::with_capacity(most);
    file.take(most as u64).read_to_end(&mut start)?;
    Ok(Some((start, length)))
}

/// Goes through a file piece by piece. `each` says `false` to stop. Gives whether it came to the end.
pub fn pieces(file: &mut dyn Read, each: &mut dyn FnMut(&[u8]) -> bool) -> std::io::Result<bool> {
    let mut piece = vec![0; 1 << 20];
    loop {
        match file.read(&mut piece) {
            Ok(0) => return Ok(true),
            Ok(got) if each(&piece[..got]) => {}
            Ok(_) => return Ok(false),
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(err) => return Err(err),
        }
    }
}

/// The checksum of a song's file, as it stands in the library: the first half of a BLAKE3 checksum.
pub fn short(sum: &blake3::Hasher) -> [u8; 16] {
    *sum.finalize().as_bytes().first_chunk().unwrap_or(&[0; 16])
}
