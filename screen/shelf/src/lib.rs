//! Reads the stick or the folder on threads of its own, and tells what it found when there is something to tell. Nobody
//! waits for it. The rules are in `../SPEC.md`.
#![forbid(unsafe_code)]

mod bring;
mod desk;
mod draw;
mod folder;
mod load;
mod place;
mod prepared;
mod shared;
mod tags;
mod visit;

pub use bring::{Brought, Coming, Later, Listener};
pub use deck_load::give_songs_back;
pub use tags::Tags;

use deck_catalogue::{Catalogue, Cover, News, Song, SongId, Source, SourceKind};
use deck_core::{Beats, Track};
use decks_wave::Wave;
use load::Loading;
use place::Reading;
use shared::Shared;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// Where to look for music.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// A stick, or a folder that our Mac app wrote: it holds a folder `DECKS`.
    Stick(PathBuf),
    /// Files that nobody prepared.
    Folder(PathBuf),
    /// The first stick with a folder `DECKS` that is put in under one of these folders, and the next one when it goes.
    Watch(Vec<PathBuf>),
}

/// One question to load a song. Each has another number, and a later one is higher.
pub type Ticket = u64;

/// What the shelf tells.
#[derive(Debug, Clone)]
pub enum Told {
    /// For the screen: hand it to `Face::tell`.
    News(News),
    /// For the deck.
    Load { ticket: Ticket, step: Step },
}

/// How the loading of a song goes. `Open` comes first and once, or `Refused` comes in its place. The steps of a track go
/// on while a newer one is being opened, because the older one is still on the deck then.
#[derive(Debug, Clone)]
pub enum Step {
    /// The first second is there: it can go on the deck (rule D6).
    Open(Opened),
    /// More of the waveform. Each holds all of it so far: its `frames` say how much of the track it covers.
    Wave(Arc<Wave>),
    /// The cover came later than the sound.
    Cover(Cover),
    /// What the tags of a file say that nobody prepared, when they came later than the sound. All that is known of the song.
    Names(Song),
    /// Beats that came after `Open`: they were found (rule D8), or the file is now known to be the one that was analysed
    /// (rule D7). `first` is the same as in [`Opened`].
    Beats { bpm: f64, beats: Arc<Beats>, first: Option<u32> },
    /// All that can be read is in memory. `whole` is false when it stopped before the end of the song: the file was cut, or
    /// the stick went. A song that is only damaged somewhere is whole, and silent there.
    End { whole: bool },
    /// With `true`, it can't come on the deck yet, because the songs before it still fill the memory (rule D12). With `false`,
    /// that is over. Only before `Open` or `Refused`.
    NoRoom(bool),
    /// It can't be played (rule D3).
    Refused { why: String },
}

/// A track that can go on the deck.
#[derive(Debug, Clone)]
pub struct Opened {
    /// Grows while it is being read.
    pub track: Arc<Track>,
    pub song: Song,
    pub cover: Option<Cover>,
    pub beats: Option<Arc<Beats>>,
    /// The number in `beats` of the first beat of a bar, 0 to 3.
    pub first: Option<u32>,
    pub wave: Option<Arc<Wave>>,
}

/// The source of the music. Dropping it ends its threads, without waiting for a slow stick.
pub struct Shelf {
    shared: Arc<Shared>,
    reading: Arc<Reading>,
    sources: u64,
    tickets: Ticket,
    /// The tracks that are being loaded: the one on the deck, and the one that comes.
    loads: Vec<Arc<Loading>>,
}

impl Shelf {
    /// `wake` is called, from any thread, each time that something is there for [`Shelf::told`]. It must be quick.
    pub fn new(place: Option<Place>, wake: impl Fn() + Send + Sync + 'static) -> Shelf {
        let shared = Arc::new(Shared::new(Box::new(wake)));
        let reading = Arc::new(Reading::new(shared.clone(), 0));
        let mut shelf = Shelf { shared, reading, sources: 0, tickets: 0, loads: Vec::new() };
        shelf.open(place);
        shelf
    }

    /// Another source. What was asked of the old one is forgotten, except a track that is being loaded: it goes on.
    pub fn open(&mut self, place: Option<Place>) {
        self.reading.end();
        self.sources += 1;
        self.reading = Arc::new(Reading::new(self.shared.clone(), self.sources));
        let reading = |path: &Path, kind| Source::Reading { name: place::name(path), kind, songs: 0 };
        let source = match &place {
            Some(Place::Stick(path)) => reading(path, SourceKind::Prepared),
            Some(Place::Folder(path)) => reading(path, SourceKind::Folder),
            Some(Place::Watch(_)) | None => Source::None,
        };
        // The songs of the old source have numbers that mean something else now.
        let news = [News::Source(source), News::Songs(Arc::new(Catalogue::default()))];
        self.shared.another_source(self.sources, news);
        match place {
            Some(place) => Reading::start(&self.reading, place),
            None => self.reading.settle(),
        }
    }

    /// What there is to tell since the last time, in order. It never waits.
    pub fn told(&mut self) -> Vec<Told> {
        self.shared.take()
    }

    /// Asks for a cover, or a small waveform. The newest question is answered first, and very old ones may be forgotten.
    pub fn cover(&self, song: SongId) {
        if let Some(visit) = self.reading.visit() {
            visit.ask_cover(song);
        }
    }

    pub fn small(&self, song: SongId) {
        if let Some(visit) = self.reading.visit() {
            visit.ask_small(song);
        }
    }

    /// Loads a song. An older one that is still being read is dropped (rule D5).
    pub fn load(&mut self, song: SongId) -> Ticket {
        self.tickets += 1;
        self.shared.want(self.tickets);
        let found = self.reading.visit().and_then(|visit| Some((visit.item(song)?, visit)));
        match found {
            Some((item, visit)) => self.loads.push(Loading::start(self.shared.clone(), self.tickets, item, visit)),
            None => self.shared.refuse(self.tickets, "This song isn't there any more.".into()),
        }
        self.loads.retain(|load| !load.over());
        self.tickets
    }

    /// Nothing is being read and nothing waits, for a test.
    pub fn quiet(&self) -> bool {
        // In this order: whoever has finished has told before.
        self.reading.quiet() && self.loads.iter().all(|load| load.over()) && self.shared.is_empty()
    }
}

impl Drop for Shelf {
    fn drop(&mut self) {
        self.reading.end();
        self.shared.end();
    }
}
