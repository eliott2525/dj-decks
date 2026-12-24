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
    ///
    /// **Which side failed:** when `from` can't be read, the half file is taken away, the answer is an error, and
    /// [`Ready::has_failed`] stays `false`: the stick is fine, and the next song can be copied. When the stick can't be
    /// written, `has_failed` is `true` afterwards, and nothing more can be written.
    pub fn copy_in(
        &self,
        place: &str,
        from: &mut dyn Read,
        each: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<Option<u64>, Problem> {
        let copied = self.change(place, |path| {
            let mut file = self.open(path)?;
            let mut piece = vec![0; 1 << 20];
            let mut length = 0;
            let given_up = loop {
                match from.read(&mut piece) {
                    Err(err) if err.kind() == ErrorKind::Interrupted => {}
                    Err(err) => break Err(Problem(format!("The music file can't be read: {err}."))),
                    Ok(0) => {
                        file.set_len(length)?;
                        file.sync_all()?;
                        return Ok(Ok(Some(length)));
                    }
                    Ok(got) if each(&piece[..got]) => {
                        file.write_all(&piece[..got])?;
                        length += got as u64;
                    }
                    Ok(_) => break Ok(None),
                }
            };
            drop(file);
            std::fs::remove_file(path)?;
            Ok(given_up)
        });
        copied.and_then(|side| side)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty folder of this test.
    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("decks-stick-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Gives some bytes and then an error, like a music file on a disk that breaks.
    struct Breaks(usize);

    impl Read for Breaks {
        fn read(&mut self, piece: &mut [u8]) -> std::io::Result<usize> {
            if self.0 == 0 {
                return Err(std::io::Error::other("the disk of the music is broken"));
            }
            let got = self.0.min(piece.len());
            self.0 -= got;
            Ok(got)
        }
    }

    /// S5 is about the stick only: a music file on the Mac that can't be read doesn't stop the other songs.
    #[test]
    fn a_source_that_cant_be_read_leaves_the_stick_usable() {
        let top = folder("source");
        let ready = Ready::test_folder(&top).unwrap();
        ready.make_folder("MUSIC").unwrap();
        let problem = ready.copy_in("MUSIC/a.mp3", &mut Breaks(3 << 20), &mut |_| true).unwrap_err();
        assert!(problem.0.contains("the disk of the music is broken"), "{problem}");
        assert!(!ready.has_failed());
        assert!(!top.join("DECKS/MUSIC/a.mp3").exists(), "the half file is still there");
        let done = ready.copy_in("MUSIC/b.mp3", &mut &[7; 100][..], &mut |_| true);
        assert_eq!(done, Ok(Some(100)));
        assert_eq!(std::fs::read(top.join("DECKS/MUSIC/b.mp3")).unwrap(), [7; 100]);
        // Stopped by the one who asked: the file is gone, and the stick is fine.
        assert_eq!(ready.copy_in("MUSIC/c.mp3", &mut &[7; 100][..], &mut |_| false), Ok(None));
        assert!(!top.join("DECKS/MUSIC/c.mp3").exists() && !ready.has_failed());
        std::fs::remove_dir_all(&top).unwrap();
    }
}
