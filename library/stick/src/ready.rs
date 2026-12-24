//! A stick that may be written to. There is no other way to write on one.

use crate::{FOLDER, Problem};
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// A stick that was repaired since it was put in, or a folder of which the owner said that it is a test.
///
/// Each file that is written is first opened and then asked on which disk it is. So a stick that is gone never means
/// that we write on the disk of the computer. After the first error, nothing more is written: the stick must be repaired
/// first (rule S5).
///
/// All places are inside the folder `DECKS`, with `/` between folders: `LIBRARY.1` or `MUSIC/3F/a.mp3`.
#[derive(Debug)]
pub struct Ready {
    top: PathBuf,
    /// The number of the disk that the folder was on when it was made ready.
    disk: u64,
    test: bool,
    failed: AtomicBool,
}

impl Ready {
    /// A folder on any disk, because the owner said that this is a test. It must be there already.
    pub fn test_folder(folder: &Path) -> Result<Ready, Problem> {
        let cant = |err| Problem(format!("The test folder {} can't be used: {err}.", folder.display()));
        let top = folder.canonicalize().map_err(cant)?;
        let about = std::fs::metadata(&top).map_err(cant)?;
        if !about.is_dir() {
            return Err(Problem(format!("{} is no folder.", folder.display())));
        }
        Ok(Ready { top, disk: about.dev(), test: true, failed: AtomicBool::new(false) })
    }

    /// The top folder of the stick, for everything that only reads.
    pub fn top(&self) -> &Path {
        &self.top
    }

    pub fn is_test(&self) -> bool {
        self.test
    }

    /// Something went wrong while writing, so nothing more is written.
    pub fn has_failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    /// Writes a file from its start, gives it this length, and waits until it is safe. An old file keeps its place on
    /// the disk. The folder has to be there.
    pub fn write_over(&self, place: &str, parts: &[&[u8]]) -> Result<(), Problem> {
        self.change(place, |path| {
            let mut file = self.open(path)?;
            parts.iter().try_for_each(|part| file.write_all(part))?;
            file.set_len(parts.iter().map(|part| part.len() as u64).sum())?;
            // Flush 1: the content, and the length that belongs to it.
            file.sync_all()?;
            // Flush 2: on FAT32 and exFAT the name, the length and the start of a file are in the folder.
            flush_folder(path.parent().unwrap_or(&self.top))
        })
    }

    /// The same for a long file that is read piece by piece. Gives the number of bytes. `each` sees every piece, and
    /// says `false` to stop: then the file is taken away again, and the answer is `None`.
    pub fn copy_in(
        &self,
        place: &str,
        from: &mut dyn Read,
        each: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<Option<u64>, Problem> {
        self.change(place, |path| {
            let mut file = self.open(path)?;
            let mut piece = vec![0; 1 << 20];
            let mut length = 0;
            loop {
                let got = match from.read(&mut piece) {
                    Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                    got => got?,
                };
                if got == 0 {
                    break;
                }
                if !each(&piece[..got]) {
                    drop(file);
                    std::fs::remove_file(path)?;
                    return Ok(None);
                }
                file.write_all(&piece[..got])?;
                length += got as u64;
            }
            file.set_len(length)?;
            file.sync_all()?;
            Ok(Some(length))
        })
    }

    /// Makes a folder, and those around it. `""` is `DECKS` itself.
    pub fn make_folder(&self, place: &str) -> Result<(), Problem> {
        self.change(place, |path| {
            let mut now = self.top.clone();
            for part in path.strip_prefix(&self.top).unwrap_or(path).components() {
                let around = now.clone();
                now.push(part);
                if now.is_dir() {
                    continue;
                }
                self.is_here(&around)?;
                std::fs::create_dir(&now)?;
                flush_folder(&around)?;
            }
            self.is_here(path)
        })
    }

    /// Waits until the names in a folder are safe, after several [`Ready::copy_in`].
    pub fn flush(&self, place: &str) -> Result<(), Problem> {
        self.change(place, flush_folder)
    }

    /// Takes a file away. One that isn't there is fine.
    pub fn remove(&self, place: &str) -> Result<(), Problem> {
        self.change(place, |path| {
            self.is_here(path.parent().unwrap_or(&self.top))?;
            match std::fs::remove_file(path) {
                Err(err) if err.kind() != ErrorKind::NotFound => Err(err),
                _ => Ok(()),
            }
        })
    }

    /// Bytes that are free.
    pub fn free(&self) -> Result<u64, Problem> {
        todo!("free space of {}", self.top.display())
    }

    fn change<T>(&self, place: &str, work: impl FnOnce(&Path) -> std::io::Result<T>) -> Result<T, Problem> {
        if self.has_failed() {
            return Err(Problem(
                "Nothing more is written after an error. Put the stick in again, so that it can be repaired.".into(),
            ));
        }
        // Nothing outside our own folder, whatever a damaged library says.
        let inside = Path::new(place).components().all(|part| matches!(part, Component::Normal(_)));
        if !inside {
            return Err(Problem(format!("{place} is no place on a stick.")));
        }
        work(&self.top.join(FOLDER).join(place)).map_err(|err| {
            self.failed.store(true, Ordering::Relaxed);
            Problem(format!("The stick can't be written: {err}."))
        })
    }

    /// Opens a file for writing, and looks on which disk it is before anything is written.
    fn open(&self, path: &Path) -> std::io::Result<File> {
        self.is_here(path.parent().unwrap_or(&self.top))?;
        let file = OpenOptions::new().write(true).create(true).truncate(false).open(path)?;
        if file.metadata()?.dev() != self.disk {
            return Err(gone());
        }
        Ok(file)
    }

    fn is_here(&self, folder: &Path) -> std::io::Result<()> {
        if std::fs::metadata(folder)?.dev() == self.disk { Ok(()) } else { Err(gone()) }
    }
}

fn gone() -> std::io::Error {
    std::io::Error::new(ErrorKind::NotFound, "it isn't there any more")
}

/// Waits until the names and sizes of the files in this folder are safe.
///
/// For files, `File::sync_all` asks for the strongest flush that a system has: `fsync` on Linux, and `F_FULLFSYNC` on
/// macOS, which also empties the memory inside the disk. Some file systems have no flush for a folder. Then the flush of
/// the file has to be enough.
fn flush_folder(folder: &Path) -> std::io::Result<()> {
    match File::open(folder)?.sync_all() {
        Err(err) if matches!(err.kind(), ErrorKind::Unsupported | ErrorKind::InvalidInput) => Ok(()),
        done => done,
    }
}
