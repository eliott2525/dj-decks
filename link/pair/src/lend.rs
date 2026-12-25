//! The player with the stick reads it for the other one. It only ever opens files to read them, and no longer than for one
//! piece, so the owner can take the stick out at any moment.

use crate::{DECKS, lock, sum_of};
use deck_wire::{Here, MOST_FILES, No, Shelf, What, Which, is_plain};
use decks_types::{AudioId, Song};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// A file that couldn't be read is tried again after this.
const AGAIN: Duration = Duration::from_secs(2);
/// A checksum that nobody has asked for in this time isn't wanted any more.
const LEFT: Duration = Duration::from_secs(1);
/// The other player wants the song on its deck, and the one that was chosen last.
const WANTED: usize = 2;
/// How much of a file is read for its checksum before the file is closed again.
const PIECE: u64 = 1 << 20;

/// One file of the library: its name, its length, and when it was written.
type Entry = (String, u64, SystemTime);

type Id = [u8; 16];

/// The checksums of the music files. One thread reads for them, one file after the other, and only while somebody waits.
#[derive(Default)]
struct Checks {
    /// Whether it is the right file, or why nobody knows and when that was.
    known: HashMap<Id, Result<bool, (No, Instant)>>,
    /// At most [`WANTED`], each with the moment when it was asked for last.
    jobs: VecDeque<(Id, Instant)>,
    works: bool,
}

pub struct Lend {
    top: PathBuf,
    now: Arc<Mutex<Now>>,
    /// Counts the tries of [`Lend::dead`], so that each one looks somewhere else.
    looks: AtomicU64,
}

#[derive(Default)]
struct Now {
    /// The stick as it was at the last question.
    stick: Option<Arc<Stick>>,
    /// The library that a thread reads at the moment.
    reading: Option<u64>,
    /// One that couldn't be read, why, and when that was.
    failed: Option<(u64, String, Instant)>,
}

/// Cheap to copy: a correction only changes `here`.
#[derive(Clone)]
struct Stick {
    here: Here,
    /// Another number when the Mac has written a library.
    library: u64,
    songs: Arc<HashMap<Id, Song>>,
    ids: Arc<[Id]>,
    checks: Arc<Mutex<Checks>>,
}

impl Lend {
    /// `top` is where the stick is when it is in. It doesn't have to be there yet.
    pub fn new(top: PathBuf) -> Lend {
        Lend { top, now: Arc::default(), looks: AtomicU64::new(0) }
    }

    /// The stick that is in at this moment. It never takes long: a library that has changed is read on another thread.
    fn stick(&self) -> Result<Arc<Stick>, No> {
        let mut now = lock(&self.now);
        let Ok(entries) = files_of(&self.top) else {
            *now = Now::default();
            return Err(No::OtherStick);
        };
        let state = number_of(entries.iter());
        let library = number_of_library(&entries);
        if let Some(stick) = now.stick.as_mut().filter(|stick| stick.library == library) {
            if stick.here.state != state {
                Arc::make_mut(stick).here.state = state;
            }
            return Ok(stick.clone());
        }
        if now.reading == Some(library) {
            return Err(No::Reading);
        }
        if let Some((_, why, when)) = now.failed.as_ref().filter(|(failed, ..)| *failed == library)
            && when.elapsed() < AGAIN
        {
            return Err(No::Unreadable(why.clone()));
        }
        let (top, later) = (self.top.clone(), self.now.clone());
        let work = move || {
            let stick = read(&top, state, library);
            // It can have been exchanged while it was read. Then the next question begins again.
            let still = files_of(&top).is_ok_and(|entries| number_of_library(&entries) == library);
            let mut now = lock(&later);
            if now.reading == Some(library) {
                now.reading = None;
                match stick {
                    _ if !still => {}
                    Ok(stick) => now.stick = Some(Arc::new(stick)),
                    Err(why) => now.failed = Some((library, why, Instant::now())),
                }
            }
        };
        if std::thread::Builder::new().name("deck-lend-read".into()).spawn(work).is_ok() {
            now.reading = Some(library);
        }
        Err(No::Reading)
    }

    fn this(&self, which: Which) -> Result<Arc<Stick>, No> {
        self.stick().and_then(|stick| if stick.here.which == which { Ok(stick) } else { Err(No::OtherStick) })
    }

    /// Does `read` for this stick. Another one can have taken its place in the meantime, at the same place and with the
    /// same names. Then what was read counts for nothing, and neither does an error.
    fn sure<T>(&self, which: Which, read: impl FnOnce(&Stick) -> Result<T, No>) -> Result<T, No> {
        let stick = self.this(which)?;
        let read = read(&stick);
        self.this(which)?;
        read.map_err(|no| self.why(&stick, no))
    }

    /// An error of one file, or of the whole stick. The other player waits only for a stick that comes back.
    fn why(&self, stick: &Stick, no: No) -> No {
        if matches!(no, No::Unreadable(_)) && self.dead(stick) { No::OtherStick } else { no }
    }

    /// A stick that is gone can still show its folder, from the memory of the computer. So a few files are tried, others
    /// each time and at other places, as for the own stick of a player. One that can be read is enough. Files that nobody
    /// may read count as dead here, unlike there: they can't be lent either.
    fn dead(&self, stick: &Stick) -> bool {
        let reads = |_| {
            let look = self.looks.fetch_add(1, Relaxed).wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let song = &stick.songs[&stick.ids[(look >> 32) as usize % stick.ids.len()]];
            let byte = || -> io::Result<()> {
                let mut file = open(&decks_store::music(&self.top, song))?;
                file.seek(SeekFrom::Start(look % song.size.max(1)))?;
                file.read(&mut [0]).map(|_| ())
            };
            !byte().is_err_and(|err| !matches!(err.kind(), io::ErrorKind::NotFound | io::ErrorKind::Interrupted))
        };
        !stick.ids.is_empty() && !(0..5).any(reads)
    }

    /// Where it is on the stick. The library says so, and never the other player.
    fn place(&self, stick: &Stick, what: &What) -> Result<PathBuf, No> {
        match what {
            What::Library(name) if is_plain(name) => Ok(self.top.join(DECKS).join(name)),
            What::Library(_) | What::Wave(_) => Err(No::Strange),
            What::Music(id) => stick.songs.get(id).map(|song| decks_store::music(&self.top, song)).ok_or(No::Unknown),
        }
    }

    fn wave(&self, stick: &Stick, id: Id) -> Result<Vec<u8>, No> {
        if !stick.songs.contains_key(&id) {
            return Err(No::Unknown);
        }
        decks_store::wave(&self.top, AudioId(id)).map_err(|err| No::Unreadable(err.to_string()))?.ok_or(No::Unknown)
    }
}

fn number_of<'a>(entries: impl Iterator<Item = &'a Entry>) -> u64 {
    let mut number = DefaultHasher::new();
    entries.for_each(|entry| entry.hash(&mut number));
    number.finish()
}

fn number_of_library(entries: &[Entry]) -> u64 {
    number_of(entries.iter().filter(|(name, ..)| name.starts_with("LIBRARY.")))
}

fn read(top: &Path, state: u64, library: u64) -> Result<Stick, String> {
    let read = decks_store::read(top).map_err(|problem| problem.to_string())?.library;
    let which = Which { stick: read.stick, number: read.number, sum: sum_of(&read) };
    let name = top.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let ids = read.songs.iter().map(|song| song.id.0).collect();
    let songs = read.songs.into_iter().map(|song| (song.id.0, song)).collect();
    Ok(Stick { here: Here { which, name, state }, library, songs: Arc::new(songs), ids, checks: Arc::default() })
}

/// The files of the library, the newest first. An error when there is no stick.
fn files_of(top: &Path) -> io::Result<Vec<Entry>> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(top.join(DECKS))? {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().filter(|name| is_plain(name)).map(str::to_owned) else { continue };
        let about = entry.metadata()?;
        if about.is_file() {
            all.push((name, about.len(), about.modified()?));
        }
        if all.len() > MOST_FILES {
            return Err(io::Error::other("no library has so many files"));
        }
    }
    all.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    Ok(all)
}

/// Opening a pipe would wait for somebody who writes into it, and a link can lead away from the stick.
fn open(path: &Path) -> io::Result<File> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::other("it isn't an ordinary file"));
    }
    File::open(path)
}

fn unreadable(err: io::Error) -> No {
    if err.kind() == io::ErrorKind::NotFound { No::Unknown } else { No::Unreadable(err.to_string()) }
}

/// Whether this file has the length and the checksum that the library says. It reads all of it, or stops with `None` when
/// nobody waits for it any more.
fn same(path: &Path, song: &Song, waits: impl Fn() -> bool) -> io::Result<Option<bool>> {
    let (mut sum, mut bytes) = (blake3::Hasher::new(), Vec::new());
    while waits() {
        let mut file = open(path)?;
        if file.metadata()?.len() != song.size {
            return Ok(Some(false));
        }
        file.seek(SeekFrom::Start(sum.count()))?;
        bytes.clear();
        file.take(PIECE).read_to_end(&mut bytes)?;
        sum.update(&bytes);
        if bytes.is_empty() || sum.count() >= song.size {
            return Ok(Some(sum.count() == song.size && sum.finalize().as_bytes().starts_with(&song.sum)));
        }
    }
    Ok(None)
}

/// Reads until there is no job left.
fn check_all(top: &Path, songs: &HashMap<Id, Song>, checks: &Mutex<Checks>) {
    let waits = |id: Id| lock(checks).jobs.iter().any(|(job, asked)| *job == id && asked.elapsed() < LEFT);
    loop {
        let id = {
            let mut checks = lock(checks);
            checks.jobs.retain(|(_, asked)| asked.elapsed() < LEFT);
            let Some((id, _)) = checks.jobs.front() else {
                checks.works = false;
                return;
            };
            *id
        };
        let known = match songs.get(&id) {
            Some(song) => same(&decks_store::music(top, song), song, || waits(id)).map_err(unreadable),
            None => Err(No::Unknown),
        };
        let mut checks = lock(checks);
        match known {
            Ok(None) => continue,
            Ok(Some(same)) => checks.known.insert(id, Ok(same)),
            Err(no) => checks.known.insert(id, Err((no, Instant::now()))),
        };
        checks.jobs.retain(|(job, _)| *job != id);
    }
}

impl Shelf for Lend {
    fn here(&self) -> Result<Option<Here>, No> {
        match self.stick() {
            Ok(stick) if self.dead(&stick) => Ok(None),
            Ok(stick) => Ok(Some(stick.here.clone())),
            Err(No::OtherStick) => Ok(None),
            Err(no) => Err(no),
        }
    }

    fn files(&self, which: Which) -> Result<Vec<(String, u64)>, No> {
        self.sure(which, |_| {
            let entries = files_of(&self.top).map_err(unreadable)?;
            Ok(entries.into_iter().map(|(name, length, _)| (name, length)).collect())
        })
    }

    fn length(&self, which: Which, what: &What) -> Result<u64, No> {
        self.sure(which, |stick| match what {
            What::Wave(id) => Ok(self.wave(stick, *id)?.len() as u64),
            what => Ok(open(&self.place(stick, what)?).and_then(|file| file.metadata()).map_err(unreadable)?.len()),
        })
    }

    fn read(&self, which: Which, what: &What, place: u64, count: usize) -> Result<Vec<u8>, No> {
        self.sure(which, |stick| {
            if let What::Wave(id) = what {
                let wave = self.wave(stick, *id)?;
                let from = usize::try_from(place).unwrap_or(usize::MAX).min(wave.len());
                return Ok(wave[from..].iter().take(count).copied().collect());
            }
            let mut file = open(&self.place(stick, what)?).map_err(unreadable)?;
            let mut bytes = Vec::with_capacity(count);
            file.seek(SeekFrom::Start(place)).map_err(unreadable)?;
            file.take(count as u64).read_to_end(&mut bytes).map_err(unreadable)?;
            Ok(bytes)
        })
    }

    fn check(&self, which: Which, id: Id) -> Result<Option<bool>, No> {
        let stick = self.this(which)?;
        if !stick.songs.contains_key(&id) {
            return Err(No::Unknown);
        }
        let mut checks = lock(&stick.checks);
        match checks.known.get(&id) {
            Some(Ok(same)) => return Ok(Some(*same)),
            Some(Err((no, when))) if when.elapsed() < AGAIN => {
                let no = no.clone();
                drop(checks);
                return Err(self.why(&stick, no));
            }
            _ => {}
        }
        let now = Instant::now();
        if let Some((_, asked)) = checks.jobs.iter_mut().find(|(job, _)| *job == id) {
            *asked = now;
        } else {
            // The one that was asked for longest ago makes room.
            let oldest = checks.jobs.iter().enumerate().min_by_key(|(_, (_, asked))| *asked).map(|(at, _)| at);
            if let Some(oldest) = oldest.filter(|_| checks.jobs.len() >= WANTED) {
                checks.jobs.remove(oldest);
            }
            checks.jobs.push_back((id, now));
        }
        if !checks.works {
            let (top, songs, all) = (self.top.clone(), stick.songs.clone(), stick.checks.clone());
            let work = move || check_all(&top, &songs, &all);
            checks.works = std::thread::Builder::new().name("deck-lend-check".into()).spawn(work).is_ok();
        }
        Ok(None)
    }
}
