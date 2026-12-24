//! A stick that may be written to. There is no other way to write on one.

use crate::{About, FOLDER, Problem, Stick};
use rustix::fs::OFlags;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// A stick that was repaired since it was put in, or a folder of which the owner said that it is a test.
///
/// Each file that is written is first opened and then asked on which disk it is. So a stick that is gone never means
/// that we write on the disk of the computer. After the first error, nothing more is written: the stick must be repaired
/// first (rule S5).
///
/// While it exists, its top folder is held open. So the system can't give its number to another disk that comes in its
/// place, and says that the stick is in use to anyone who wants to take it off.
///
/// All places are inside the folder `DECKS`, with `/` between folders: `LIBRARY.1` or `MUSIC/3F/a.mp3`.
#[derive(Debug)]
pub struct Ready {
    top: PathBuf,
    /// The number of the disk that the folder was on when it was made ready.
    disk: u64,
    /// The top folder itself, held open.
    here: File,
    /// `None` for a folder that is a test.
    stick: Option<Stick>,
    failed: AtomicBool,
}

impl Ready {
    /// A folder on any disk, because the owner said that this is a test. It must be there already.
    pub fn test_folder(folder: &Path) -> Result<Ready, Problem> {
        let cant = |err| Problem(format!("The test folder {} can't be used: {err}.", folder.display()));
        let top = folder.canonicalize().map_err(cant)?;
        if !std::fs::metadata(&top).map_err(cant)?.is_dir() {
            return Err(Problem(format!("{} is no folder.", folder.display())));
        }
        Ready::open_top(top, None).map_err(cant)
    }

    /// Only called right after a repair, or after a clean unmount of a stick that was ready.
    pub(crate) fn repaired(stick: Stick) -> Result<Ready, Problem> {
        let about = stick.about();
        let cant = |err| Problem(format!("\"{}\" can't be opened after the repair: {err}.", about.name));
        let ready = Ready::open_top(about.folder.clone(), Some(stick.clone())).map_err(cant)?;
        // It could have been pulled out just before the folder was opened. Then that is a folder of the computer.
        stick.is_here()?;
        Ok(ready)
    }

    fn open_top(top: PathBuf, stick: Option<Stick>) -> std::io::Result<Ready> {
        let here = File::open(&top)?;
        Ok(Ready { disk: here.metadata()?.dev(), top, here, stick, failed: AtomicBool::new(false) })
    }

    /// What the owner sees of the stick, as it was when it was made ready. `None` for a test folder.
    pub fn about(&self) -> Option<&About> {
        self.stick.as_ref().map(Stick::about)
    }

    /// Takes the stick off and mounts it again. Then everything that is read comes from the stick, and not from the
    /// memory of the computer (rule S7). After an error while writing, it is also repaired (rule S5). Its folder can be
    /// another one afterwards. A test folder stays as it is.
    pub fn again(self) -> Result<Ready, Problem> {
        let failed = self.has_failed();
        let Some(stick) = self.stick.clone() else { return Ok(self) };
        // Held open, it couldn't be taken off.
        drop(self.here);
        Ready::repaired(stick.off_and_on(failed)?)
    }

    /// Takes the stick off, so that it can be pulled out. A test folder stays as it is.
    pub fn eject(self) -> Result<(), Problem> {
        drop(self.here);
        self.stick.map_or(Ok(()), Stick::eject)
    }

    /// The top folder of the stick, for everything that only reads.
    pub fn top(&self) -> &Path {
        &self.top
    }

    pub fn is_test(&self) -> bool {
        self.stick.is_none()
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
                self.is_here(&around)?;
                no_link(&now)?;
                if now.is_dir() {
                    // A power cut can leave a new folder on exFAT that is only half empty. The repair program of Linux
                    // calls it good, but nothing can be written in it. So an empty one is made again.
                    let empty = std::fs::read_dir(&now).is_ok_and(|mut all| all.next().is_none());
                    if !empty {
                        continue;
                    }
                    std::fs::remove_dir(&now)?;
                }
                std::fs::create_dir(&now)?;
                flush_folder(&around)?;
            }
            self.is_here(path)
        })
    }

    /// Waits until the content of a file is safe that is there already. Another program can have written it, and been
    /// stopped before it waited itself. The names in its folder need a [`Ready::flush`] too.
    pub fn flush_file(&self, place: &str) -> Result<(), Problem> {
        self.change(place, |path| {
            self.is_here(path.parent().unwrap_or(&self.top))?;
            no_link(path)?;
            File::open(path)?.sync_all()
        })
    }

    /// Waits until the names in a folder are safe, after several [`Ready::copy_in`].
    pub fn flush(&self, place: &str) -> Result<(), Problem> {
        self.change(place, flush_folder)
    }

    /// Takes a file away. One that isn't there is fine.
    pub fn remove(&self, place: &str) -> Result<(), Problem> {
        self.change(place, |path| {
            self.is_here(&self.top)?;
            let removed = self.is_here(path.parent().unwrap_or(&self.top)).and_then(|()| std::fs::remove_file(path));
            match removed {
                // Not even its folder is there, or only the file is gone. The stick itself is here.
                Err(err) if err.kind() == ErrorKind::NotFound => self.is_here(&self.top),
                done => done,
            }
        })
    }

    /// Bytes that are free. Each file needs a little more than its length: up to one block of the stick, which can be
    /// 128 KB or more.
    pub fn free(&self) -> Result<u64, Problem> {
        let free = self.is_here(&self.top).and_then(|()| crate::stick::free(&self.top));
        free.map_err(|err| Problem(format!("The stick doesn't say how much room it has: {err}.")))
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
            let hint = if cfg!(target_os = "macos") && err.kind() == ErrorKind::PermissionDenied {
                " Allow it in System Settings, Privacy & Security, Files and Folders: switch on Removable Volumes for the \
                 program that you use."
            } else {
                ""
            };
            match err.kind() {
                ErrorKind::NotFound => {
                    Problem("The stick can't be written: it, or one of our folders on it, isn't there any more.".into())
                }
                ErrorKind::StorageFull => Problem("The stick can't be written: it is full.".into()),
                _ => Problem(format!("The stick can't be written: {err}.{hint}")),
            }
        })
    }

    /// Opens a file for writing, and looks on which disk it is before anything is written.
    fn open(&self, path: &Path) -> std::io::Result<File> {
        self.is_here(path.parent().unwrap_or(&self.top))?;
        no_link(path)?;
        let mut how = OpenOptions::new();
        // The system itself refuses a link that was made in the last moment.
        how.write(true).create(true).truncate(false).custom_flags(OFlags::NOFOLLOW.bits() as i32);
        let file = how.open(path)?;
        if file.metadata()?.dev() != self.disk {
            return Err(gone());
        }
        Ok(file)
    }

    /// The stick is here, and this folder is on it and in it. A link in a test folder could lead to files of the owner that
    /// have nothing to do with us. A stick can't have links.
    fn is_here(&self, folder: &Path) -> std::io::Result<()> {
        let inside = folder.strip_prefix(&self.top).unwrap_or(folder).components();
        let mut now = self.top.clone();
        for part in inside {
            now.push(part);
            no_link(&now)?;
        }
        // The first one fails when the stick was pulled out, even if another one has its folder now.
        let same = self.here.metadata()?.dev() == self.disk && std::fs::metadata(folder)?.dev() == self.disk;
        if same { Ok(()) } else { Err(gone()) }
    }
}

/// What isn't there is no link either.
fn no_link(path: &Path) -> std::io::Result<()> {
    if path.is_symlink() {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        return Err(std::io::Error::other(format!("{name} is a link that leads somewhere else")));
    }
    Ok(())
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

    #[test]
    fn a_folder_with_files_stays_when_it_is_made_again() {
        let top = folder("again");
        let ready = Ready::test_folder(&top).unwrap();
        ready.make_folder("MUSIC/3F").unwrap();
        ready.make_folder("MUSIC/3F").unwrap();
        ready.copy_in("MUSIC/3F/a.mp3", &mut &[7; 100][..], &mut |_| true).unwrap();
        ready.make_folder("MUSIC/3F").unwrap();
        ready.make_folder("MUSIC/40").unwrap();
        ready.make_folder("").unwrap();
        assert_eq!(std::fs::read(top.join("DECKS/MUSIC/3F/a.mp3")).unwrap(), [7; 100]);
        assert!(top.join("DECKS/MUSIC/40").is_dir());
        std::fs::remove_dir_all(&top).unwrap();
    }

    /// Only a test folder on a disk of the computer can have links. Whatever they lead to stays as it is.
    #[test]
    fn nothing_is_written_or_taken_away_through_a_link() {
        let top = folder("links");
        let outside = folder("links-outside");
        std::fs::write(outside.join("a.mp3"), "precious").unwrap();
        std::fs::create_dir(outside.join("empty")).unwrap();
        std::fs::create_dir_all(top.join("DECKS/MUSIC")).unwrap();
        let link = |to: &str, from: &str| std::os::unix::fs::symlink(outside.join(to), top.join(from)).unwrap();
        link("", "DECKS/MUSIC/3F");
        link("empty", "DECKS/MUSIC/40");
        link("a.mp3", "DECKS/LIBRARY.2");
        link("nowhere", "DECKS/LIBRARY.3");
        type Try<'a> = &'a dyn Fn(&Ready) -> Result<(), Problem>;
        let tries: [(&str, Try); 9] = [
            ("write over", &|to| to.write_over("LIBRARY.2", &[b"new"])),
            ("write over a link to nothing", &|to| to.write_over("LIBRARY.3", &[b"new"])),
            ("write in a folder", &|to| to.write_over("MUSIC/3F/a.mp3", &[b"new"])),
            ("copy", &|to| to.copy_in("LIBRARY.2", &mut &b"new"[..], &mut |_| true).map(|_| ())),
            ("copy in a folder", &|to| to.copy_in("MUSIC/3F/a.mp3", &mut &b"new"[..], &mut |_| true).map(|_| ())),
            ("take away", &|to| to.remove("MUSIC/3F/a.mp3")),
            ("make a folder", &|to| to.make_folder("MUSIC/3F")),
            ("make an empty folder", &|to| to.make_folder("MUSIC/40")),
            ("make a folder in it", &|to| to.make_folder("MUSIC/3F/new")),
        ];
        for (what, work) in tries {
            let ready = Ready::test_folder(&top).unwrap();
            let problem = work(&ready).expect_err(what);
            assert!(problem.0.contains("is a link that leads somewhere else"), "{what}: {problem}");
            assert!(ready.has_failed(), "{what}");
        }
        assert_eq!(std::fs::read(outside.join("a.mp3")).unwrap(), b"precious");
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 2);
        // The link itself is ours to take away.
        Ready::test_folder(&top).unwrap().remove("LIBRARY.2").unwrap();
        assert!(outside.join("a.mp3").exists() && !top.join("DECKS/LIBRARY.2").is_symlink());
        std::fs::remove_dir_all(&top).unwrap();
        std::fs::remove_dir_all(&outside).unwrap();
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
