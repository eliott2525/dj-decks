//! One stick or folder, from the moment it is there until it goes: its songs, its covers and its small waveforms.

use crate::desk::Desk;
use crate::place::{self, DECKS};
use crate::prepared::{self, Known};
use crate::shared::{Shared, guarded, thread};
use crate::{folder, load};
use deck_catalogue::{Catalogue, Cover, Group, News, Playlist, Song, SongId, Source, SourceKind, What};
use decks_wave::{Column, Wave};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Covers are kept for a moment, because the song that is looked at is often the one that is loaded next. Each takes
/// 1.7 MB.
const COVERS: usize = 12;
/// Columns of a small waveform.
const SMALL: usize = 64;
/// A stick that can't be read is tried again after this: a Mac may still be writing it.
const AGAIN: Duration = Duration::from_secs(2);

/// Where a song is, and what is known about it.
pub struct Item {
    pub id: SongId,
    pub file: PathBuf,
    pub song: Song,
    /// Only for a song that our Mac app prepared.
    pub known: Option<Known>,
}

#[derive(Default)]
struct Music {
    songs: Arc<Catalogue>,
    /// One for each song.
    files: Arc<Vec<(PathBuf, Option<Known>)>>,
}

pub struct Visit {
    pub shared: Arc<Shared>,
    source: u64,
    pub kind: SourceKind,
    pub name: String,
    pub top: PathBuf,
    over: AtomicBool,
    read: AtomicBool,
    music: Mutex<Music>,
    covers: Arc<Desk>,
    smalls: Arc<Desk>,
    kept: Mutex<Vec<(SongId, Option<Cover>)>>,
    /// Small waveforms of tracks that were loaded and that nobody had prepared.
    drawn: Mutex<HashMap<SongId, Arc<[Column]>>>,
    /// The BPM of those, as it was found.
    found: Mutex<HashMap<SongId, f64>>,
    disk: AtomicU64,
    looks: AtomicU64,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Visit {
    pub fn new(shared: Arc<Shared>, source: u64, kind: SourceKind, top: PathBuf) -> Visit {
        // `.` has no name.
        let name = Some(place::name(&top)).filter(|name| !name.is_empty() && name != "..");
        let name = name.or_else(|| Some(place::name(&top.canonicalize().ok()?))).unwrap_or_default();
        let visit = Visit {
            shared,
            source,
            kind,
            name,
            top,
            over: AtomicBool::new(false),
            read: AtomicBool::new(false),
            music: Mutex::default(),
            covers: Arc::default(),
            smalls: Arc::default(),
            kept: Mutex::default(),
            drawn: Mutex::default(),
            found: Mutex::default(),
            disk: AtomicU64::new(0),
            looks: AtomicU64::new(0),
        };
        visit.disk.store(visit.disk().unwrap_or(0), SeqCst);
        visit
    }

    pub fn start(this: &Arc<Visit>) {
        let visit = this.clone();
        this.tell(News::Source(this.reading(0)));
        if !thread("deck-shelf-read", move || visit.read_all()) {
            this.unreadable("The computer has no room for more work.".into());
        }
    }

    /// Everything that belongs to it stops as soon as it can. Nobody waits for that.
    pub fn end(&self) {
        self.over.store(true, SeqCst);
        self.covers.end();
        self.smalls.end();
    }

    pub fn over(&self) -> bool {
        self.over.load(SeqCst)
    }

    pub fn quiet(&self) -> bool {
        self.over() || self.read.load(SeqCst) && self.covers.quiet() && self.smalls.quiet()
    }

    /// `false` when it is gone, or nobody wants it any more.
    pub fn tell(&self, news: News) -> bool {
        !self.over() && self.shared.news(self.source, news)
    }

    fn reading(&self, songs: usize) -> Source {
        Source::Reading { name: self.name.clone(), kind: self.kind, songs }
    }

    fn unreadable(&self, why: String) {
        self.read.store(true, SeqCst);
        // A stick that was pulled out in the middle is gone, and whoever watches it says so.
        if self.is_there() {
            let (name, kind) = (self.name.clone(), self.kind);
            self.tell(News::Source(Source::Unreadable { name, kind, why }));
        }
    }

    fn read_all(self: Arc<Self>) {
        while !self.over() {
            let read = guarded(|| match self.kind {
                SourceKind::Prepared => prepared::read(&self),
                SourceKind::Folder => folder::read(&self),
                SourceKind::Player(_) => Err("Another player has it.".into()),
            });
            let why = match read {
                Some(Ok(())) => {
                    self.tell(News::Source(Source::Ready { name: self.name.clone(), kind: self.kind }));
                    self.read.store(true, SeqCst);
                    return;
                }
                Some(Err(why)) => why,
                None => "Something on it stopped the program that reads it.".into(),
            };
            if !self.read.load(SeqCst) {
                self.unreadable(why);
            }
            std::thread::sleep(AGAIN);
        }
    }

    /// All songs, or more of them than before. `files` has one for each song.
    pub fn songs(&self, songs: Catalogue, files: Vec<(PathBuf, Option<Known>)>, whole: bool) {
        let songs = Arc::new(songs);
        let many = songs.songs().len();
        let mut music = lock(&self.music);
        *music = Music { songs: songs.clone(), files: Arc::new(files) };
        // Told while it is held, so that `found` can't tell about older songs after this.
        self.tell(News::Songs(songs));
        drop(music);
        if !whole {
            self.tell(News::Source(self.reading(many)));
        }
    }

    pub fn item(&self, id: SongId) -> Option<Item> {
        let music = lock(&self.music);
        let (file, known) = music.files.get(id as usize)?;
        Some(Item { id, file: file.clone(), song: music.songs.song(id)?.clone(), known: known.clone() })
    }

    pub fn ask_cover(self: &Arc<Self>, song: SongId) {
        self.covers.ask("deck-shelf-covers", song, || {
            let visit = self.clone();
            Box::new(move |song| {
                let cover = visit.cover(song);
                visit.tell(News::Cover { song, cover });
            })
        });
    }

    pub fn ask_small(self: &Arc<Self>, song: SongId) {
        self.smalls.ask("deck-shelf-small", song, || {
            let visit = self.clone();
            Box::new(move |song| {
                let columns = guarded(|| visit.small(song)).flatten();
                visit.tell(News::Small { song, columns });
            })
        });
    }

    fn cover(&self, song: SongId) -> Option<Cover> {
        if let Some(cover) = self.kept(song) {
            return cover;
        }
        self.shared.track_first();
        let cover = load::cover(&self.item(song)?.file);
        self.keep(song, cover.clone());
        cover
    }

    /// `Some(None)`: we looked, and this song has no cover.
    pub fn kept(&self, song: SongId) -> Option<Option<Cover>> {
        lock(&self.kept).iter().find(|(own, _)| *own == song).map(|(_, cover)| cover.clone())
    }

    pub fn keep(&self, song: SongId, cover: Option<Cover>) {
        let mut kept = lock(&self.kept);
        kept.retain(|(own, _)| *own != song);
        if kept.len() >= COVERS {
            kept.remove(0);
        }
        kept.push((song, cover));
    }

    fn small(&self, song: SongId) -> Option<Arc<[Column]>> {
        if let Some(columns) = lock(&self.drawn).get(&song) {
            return Some(columns.clone());
        }
        self.shared.track_first();
        let wave = prepared::wave(&self.top, &self.item(song)?.known?)?;
        Some(wave.overview(SMALL).into())
    }

    /// A track that nobody had prepared was drawn, so its row can have a waveform now.
    pub fn drew(&self, song: SongId, wave: &Wave) {
        let columns: Arc<[Column]> = wave.overview(SMALL).into();
        lock(&self.drawn).insert(song, columns.clone());
        self.tell(News::Small { song, columns: Some(columns) });
    }

    /// Nobody had prepared this track, and its beats were found: the lists say the same as the deck.
    pub fn found(&self, song: SongId, bpm: f64) {
        lock(&self.found).insert(song, bpm);
        loop {
            let all = lock(&self.music).songs.clone();
            let same = |known: f64| (known - bpm).abs() < 0.05;
            if all.song(song).is_none_or(|song| song.bpm.is_some_and(same)) || self.over() {
                return;
            }
            // Sorting thousands of songs takes a moment, and nobody waits for the lock meanwhile.
            let what = |name| What::Behind { group: Group::Playlist, name };
            let playlists = all.names(Group::Playlist).iter().enumerate();
            let playlists = playlists
                .map(|(at, name)| Playlist { name: name.words.clone(), songs: all.list(what(at), None, false) });
            let new = Arc::new(Catalogue::new(self.with_found(all.songs().to_vec()), playlists.collect()));
            let mut music = lock(&self.music);
            if Arc::ptr_eq(&music.songs, &all) {
                music.songs = new.clone();
                self.tell(News::Songs(new));
                return;
            }
        }
    }

    /// The songs with the BPM that was found, where one was.
    pub fn with_found(&self, mut songs: Vec<Song>) -> Vec<Song> {
        for (id, bpm) in lock(&self.found).iter() {
            if let Some(song) = songs.get_mut(*id as usize) {
                song.bpm = Some(*bpm);
            }
        }
        songs
    }

    /// The disk that holds it, when it is there.
    fn disk(&self) -> Option<u64> {
        let folder = if self.kind == SourceKind::Prepared && self.top.join(DECKS).exists() {
            self.top.join(DECKS)
        } else {
            self.top.clone()
        };
        std::fs::metadata(folder).ok().filter(|about| about.is_dir()).map(|about| place::disk(&about))
    }

    /// Both ways to go: the folder isn't there any more, or it is, and nothing in it can be read.
    pub fn is_there(&self) -> bool {
        self.disk().is_some_and(|disk| disk == self.disk.load(SeqCst))
            && self.has_its_folder()
            && !matches!(std::fs::read_dir(&self.top).map(|mut all| all.next()), Err(_) | Ok(Some(Err(_))))
            && (self.can_be_read(1) || self.can_be_read(4))
    }

    /// A stick that was read has its folder `DECKS`.
    fn has_its_folder(&self) -> bool {
        let read = self.kind == SourceKind::Prepared && !lock(&self.music).files.is_empty();
        !read || std::fs::read_dir(self.top.join(DECKS)).is_ok()
    }

    /// Reads one byte of a few files, others each time. One that can be read is enough.
    pub fn can_be_read(&self, tries: usize) -> bool {
        let files = lock(&self.music).files.clone();
        files.is_empty()
            || (0..tries).any(|_| {
                // Any numbers that jump around will do.
                let look = self.looks.fetch_add(1, SeqCst).wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                let file = files.get((look >> 32) as usize % files.len()).map(|(file, _)| file);
                file.is_some_and(|file| !place::fails(file, (look & 0xffff) as f64 / 65_536.0))
            })
    }
}
