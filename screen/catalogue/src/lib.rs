//! All songs of a stick or a folder, in every order that the screen shows, and the search. It is made once on a thread of
//! its own, and never changes after that. No files, no threads, no clock. The rules are in `../SPEC.md`.
#![forbid(unsafe_code)]

mod news;

pub use decks_types::Key;
pub use news::{Cover, News, Source, SourceKind, Square};

/// The place of a song in [`Catalogue::songs`]. It stays the same when a folder is still being read and more songs come.
pub type SongId = u32;

/// What the screen shows of a song.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Song {
    /// Never empty: a song without a title has the name of its file.
    pub title: String,
    /// The rest can be empty.
    pub artist: String,
    pub album: String,
    pub genre: String,
    /// 0 when nobody knows it yet.
    pub seconds: f64,
    pub bpm: Option<f64>,
    pub key: Option<Key>,
    /// Days since 1 January 1970.
    pub added: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playlist {
    pub name: String,
    /// In the order of the owner. A song can be there twice.
    pub songs: Vec<SongId>,
}

/// What a list can be sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum By {
    Title,
    Artist,
    Bpm,
    Key,
    Added,
}

/// The kinds of lists that first show names to choose from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Artist,
    Bpm,
    Key,
    Playlist,
}

/// One line of such a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    pub words: String,
    /// How many songs are behind it.
    pub many: usize,
}

/// Which songs a list holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum What<'a> {
    All,
    /// The songs behind line `name` of [`Catalogue::names`].
    Behind {
        group: Group,
        name: usize,
    },
    /// What goes well with this key and this tempo (rule L13).
    Matching {
        key: Option<Key>,
        bpm: f64,
    },
    These(&'a [SongId]),
    /// What the search finds for this text (rules S1 and S2).
    Found(&'a str),
}

/// Which keys of the search still lead to a song (rule S3).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Next {
    /// Sorted, in small letters: `a` to `z` and `0` to `9`.
    pub letters: Vec<char>,
    pub space: bool,
}

/// All songs. Making one takes a moment: do it away from the screen.
#[derive(Debug, Clone, Default)]
pub struct Catalogue {
    songs: Vec<Song>,
}

impl Catalogue {
    pub fn new(songs: Vec<Song>, playlists: Vec<Playlist>) -> Catalogue {
        let _ = playlists;
        Catalogue { songs }
    }

    pub fn songs(&self) -> &[Song] {
        &self.songs
    }

    pub fn song(&self, id: SongId) -> Option<&Song> {
        self.songs.get(id as usize)
    }

    /// The lines of a list of names, in order. Only names with a song behind them, but every playlist.
    pub fn names(&self, group: Group) -> &[Name] {
        let _ = group;
        &[]
    }

    /// The songs of a list, in order. `None` keeps the order that the list has by itself. `down` turns it round.
    pub fn list(&self, what: What, by: Option<By>, down: bool) -> Vec<SongId> {
        let _ = (what, by, down);
        (0..self.songs.len() as SongId).collect()
    }

    pub fn next(&self, typed: &str) -> Next {
        let _ = typed;
        Next::default()
    }

    /// The big letters while a long list runs under the knob (rule L2).
    pub fn letter(&self, id: SongId, by: By, today: u32) -> String {
        let _ = (id, by, today);
        String::new()
    }
}
