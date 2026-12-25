//! Finds the stick or the folder, notices that it goes, and that it comes back (rules N1 to N4).

use crate::Place;
use crate::shared::{Shared, thread};
use crate::visit::Visit;
use deck_catalogue::{News, Source, SourceKind};
use std::fs::Metadata;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// The folder at the top of a stick that our Mac app wrote.
pub const DECKS: &str = "DECKS";
/// How often we look whether it is still there. A stick that is pulled out must be noticed within a second.
const LOOK: Duration = Duration::from_millis(300);
/// So many files must give an error, one after the other, before the whole stick counts as gone. One can be damaged.
const TRIES: usize = 4;

/// The name of a stick or a folder.
pub fn name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// One source, as long as it is the one that was asked for.
pub struct Reading {
    shared: Arc<Shared>,
    number: u64,
    over: AtomicBool,
    /// The first look is over.
    settled: AtomicBool,
    visit: Mutex<Option<Arc<Visit>>>,
}

impl Reading {
    pub fn new(shared: Arc<Shared>, number: u64) -> Reading {
        Reading {
            shared,
            number,
            over: AtomicBool::new(false),
            settled: AtomicBool::new(false),
            visit: Mutex::default(),
        }
    }

    pub fn start(this: &Arc<Reading>, place: Place) {
        let reading = this.clone();
        if !thread("deck-shelf-watch", move || reading.watch(&place)) {
            this.settle();
        }
    }

    /// The stick that is there, or the one that was there last.
    pub fn visit(&self) -> Option<Arc<Visit>> {
        self.visit.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn settle(&self) {
        self.settled.store(true, SeqCst);
    }

    pub fn quiet(&self) -> bool {
        self.settled.load(SeqCst) && self.visit().is_none_or(|visit| visit.quiet())
    }

    pub fn end(&self) {
        self.over.store(true, SeqCst);
        if let Some(visit) = self.visit() {
            visit.end();
        }
    }

    fn over(&self) -> bool {
        self.over.load(SeqCst)
    }

    fn unreadable(&self, top: &Path, kind: SourceKind, why: &str) -> Source {
        Source::Unreadable { name: name(top), kind, why: why.into() }
    }

    fn watch(&self, place: &Place) {
        let kind = if matches!(place, Place::Folder(_)) { SourceKind::Folder } else { SourceKind::Prepared };
        let mut first = !matches!(place, Place::Watch(_));
        // Why the folder that is there can't be read, as it was said last.
        let mut refused = None;
        while !self.over() {
            let there = look(place).filter(|top| {
                // After errors, a dead stick can still have its folder. It is only back when all of it can be read.
                self.visit().is_none_or(|old| old.top != *top || old.can_be_read(TRIES))
            });
            let Some(top) = there else {
                if std::mem::take(&mut first) | refused.take().is_some() {
                    let none = match place {
                        Place::Folder(path) => self.unreadable(path, kind, "It isn't there."),
                        _ => Source::None,
                    };
                    self.shared.news(self.number, News::Source(none));
                }
                self.settle();
                std::thread::sleep(LOOK);
                continue;
            };
            first = false;
            if let Err(err) = std::fs::read_dir(&top) {
                // Not gone, and nothing can be done here. So it is tried again slowly, and said once.
                let why = match err.kind() {
                    ErrorKind::PermissionDenied if cfg!(target_os = "macos") => {
                        "Allow it in System Settings, Privacy & Security, Files & Folders.".into()
                    }
                    ErrorKind::PermissionDenied => "This program isn't allowed to read it.".into(),
                    _ => err.to_string(),
                };
                if refused.as_ref() != Some(&why) {
                    self.shared.news(self.number, News::Source(self.unreadable(&top, kind, &why)));
                    refused = Some(why);
                }
                self.settle();
                std::thread::sleep(LOOK);
                continue;
            }
            refused = None;
            let visit = Arc::new(Visit::new(self.shared.clone(), self.number, kind, top));
            *self.visit.lock().unwrap_or_else(PoisonError::into_inner) = Some(visit.clone());
            // `end` can have come just before the line above.
            if self.over() {
                visit.end();
                return;
            }
            Visit::start(&visit);
            self.settle();
            while !self.over() && visit.is_there() {
                std::thread::sleep(LOOK);
            }
            visit.end();
            if !self.over() {
                let gone = Source::Gone { name: visit.name.clone(), kind };
                self.shared.news(self.number, News::Source(gone));
            }
        }
    }
}

/// Where the music is now.
fn look(place: &Place) -> Option<PathBuf> {
    match place {
        Place::Stick(path) | Place::Folder(path) => path.is_dir().then(|| path.clone()),
        Place::Watch(folders) => folders.iter().find_map(|folder| find(folder)),
    }
}

/// A stick is in the folder itself, or one deeper: Linux has a folder for each person first.
fn find(folder: &Path) -> Option<PathBuf> {
    let is_stick = |path: &PathBuf| path.join(DECKS).is_dir();
    if is_stick(&folder.to_path_buf()) {
        return Some(folder.to_path_buf());
    }
    let inside = |folder: &Path| {
        let mut all: Vec<PathBuf> =
            std::fs::read_dir(folder).map(|all| all.flatten().map(|one| one.path()).collect()).unwrap_or_default();
        all.sort();
        all
    };
    let first = inside(folder);
    if let Some(stick) = first.iter().find(|path| is_stick(path)) {
        return Some(stick.clone());
    }
    // A link here often leads to the whole disk of the computer.
    let real = first.iter().filter(|path| path.symlink_metadata().is_ok_and(|about| about.is_dir()));
    real.flat_map(|path| inside(path)).find(is_stick)
}

/// Another disk has another number, and an empty folder where a stick was mounted belongs to another disk.
pub fn disk(about: &Metadata) -> u64 {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::dev(about);
    #[cfg(not(unix))]
    0
}

/// Whether a file gives an error that a file on a good stick doesn't give. `at` is a place in it, as a part of the whole:
/// another one each time, because the computer remembers what it has read.
pub fn fails(file: &Path, at: f64) -> bool {
    let read = || {
        let about = std::fs::metadata(file)?;
        if !about.is_file() || about.len() == 0 {
            return Ok(());
        }
        let mut file = std::fs::File::open(file)?;
        file.seek(SeekFrom::Start((at.clamp(0.0, 1.0) * (about.len() - 1) as f64) as u64))?;
        file.read(&mut [0]).map(|_| ())
    };
    let read: std::io::Result<()> = read();
    read.is_err_and(|err| {
        !matches!(err.kind(), ErrorKind::NotFound | ErrorKind::PermissionDenied | ErrorKind::Interrupted)
    })
}
