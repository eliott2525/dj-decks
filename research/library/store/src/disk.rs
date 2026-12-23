//! The few things that we do with a disk.

use crate::Problem;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

/// The only folder that we use on a stick.
pub const FOLDER: &str = "DECKS";

pub fn stick_problem(what: &str, err: impl std::fmt::Display) -> Problem {
    Problem::Stick(format!("The stick can't be {what}: {err}."))
}

/// Our folder on this stick, or `None` when it has none.
pub fn folder(stick: &Path) -> Result<Option<PathBuf>, Problem> {
    let there = |path: &Path| match std::fs::metadata(path) {
        Ok(data) if data.is_dir() => Ok(true),
        Ok(_) => Err(Problem::Stick(format!("{} is no folder.", path.display()))),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(err) => Err(stick_problem("read", err)),
    };
    if !there(stick)? {
        return Err(Problem::Stick("The stick isn't there.".into()));
    }
    let folder = stick.join(FOLDER);
    Ok(there(&folder)?.then_some(folder))
}

/// Our folder on this stick. Makes it when it isn't there. It never makes the folder of the stick itself: without the
/// stick, we would write on the disk of the computer.
pub fn make_folder(stick: &Path) -> Result<PathBuf, Problem> {
    if let Some(folder) = folder(stick)? {
        return Ok(folder);
    }
    let folder = stick.join(FOLDER);
    std::fs::create_dir(&folder).and_then(|()| flush_folder(stick)).map_err(|err| stick_problem("written", err))?;
    Ok(folder)
}

/// Waits until the names and sizes of the files in this folder are safe.
///
/// For files, `File::sync_all` asks for the strongest flush that a system has: `fsync` on Linux, and `F_FULLFSYNC` on
/// macOS, which also empties the memory inside the disk. Some file systems have no flush for a folder. Then the flush of
/// the file has to be enough.
pub fn flush_folder(folder: &Path) -> std::io::Result<()> {
    match File::open(folder)?.sync_all() {
        Err(err) if matches!(err.kind(), ErrorKind::Unsupported | ErrorKind::InvalidInput) => Ok(()),
        done => done,
    }
}

/// Writes over a file from its start, gives it this length, and waits until it is safe. An old file keeps its place on
/// the disk. So the table that says which parts of the disk are free only changes when the file grows or shrinks.
pub fn write_over(path: &Path, parts: &[&[u8]]) -> std::io::Result<()> {
    let mut file = OpenOptions::new().write(true).create(true).truncate(false).open(path)?;
    parts.iter().try_for_each(|part| file.write_all(part))?;
    file.set_len(parts.iter().map(|part| part.len() as u64).sum())?;
    // Flush 1: the content, and the length that belongs to it.
    file.sync_all()?;
    // Flush 2: on FAT32 and exFAT the name, the length and the start of a file are in the folder. A new file whose
    // folder isn't safe can be gone after a power cut, with all of its content on the disk.
    flush_folder(path.parent().unwrap_or(Path::new(".")))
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
