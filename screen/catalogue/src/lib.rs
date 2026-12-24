//! All songs of a stick or a folder, in every order that the screen shows, and the search. It is made once on a thread of
//! its own, and never changes after that. No files, no threads, no clock. The rules are in `../SPEC.md`.
#![forbid(unsafe_code)]

mod groups;
mod news;
mod order;
mod search;

pub use decks_types::Key;
use groups::Groups;
pub use news::{Cover, News, Source, SourceKind, Square};
use order::Orders;
use search::Words;
use std::fmt;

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
#[derive(Clone, Default)]
pub struct Catalogue {
    songs: Vec<Song>,
    orders: Orders,
    groups: Groups,
    words: Words,
}

impl Catalogue {
    /// Songs that a playlist names and that don't exist are left out of it.
    pub fn new(mut songs: Vec<Song>, playlists: Vec<Playlist>) -> Catalogue {
        for song in &mut songs {
            // A file can say anything, and a number that is no number has no place in an order.
            song.bpm = song.bpm.filter(|bpm| bpm.is_finite() && *bpm > 0.0);
            song.key = song.key.filter(|key| key.tonic < 12);
            if !(song.seconds.is_finite() && song.seconds > 0.0) {
                song.seconds = 0.0;
            }
        }
        let words = Words::new(&songs);
        let orders = Orders::new(&songs);
        let groups = Groups::new(&songs, playlists, &orders);
        Catalogue { songs, orders, groups, words }
    }

    pub fn songs(&self) -> &[Song] {
        &self.songs
    }

    pub fn song(&self, id: SongId) -> Option<&Song> {
        self.songs.get(id as usize)
    }

    /// The lines of a list of names, in order. Only names with a song behind them, but every playlist.
    pub fn names(&self, group: Group) -> &[Name] {
        self.groups.names(group)
    }

    /// The songs of a list, in order. `None` keeps the order that the list has by itself: a playlist that of the owner,
    /// the search the best ones first, a key and what matches by BPM, and the others by title. `down` turns it round, and
    /// what nobody knows stays last.
    ///
    /// Nothing typed finds nothing. [`By::Added`] begins with the newest.
    pub fn list(&self, what: What, by: Option<By>, down: bool) -> Vec<SongId> {
        let sorted = |songs: &[SongId], by: By| self.orders.sorted(songs, by, down);
        let as_it_is = |mut songs: Vec<SongId>| {
            if down {
                songs.reverse();
            }
            songs
        };
        match what {
            What::All => self.orders.all(by.unwrap_or(By::Title), down),
            What::Behind { group, name } => {
                let songs = self.groups.behind(group, name);
                match (by, group) {
                    (Some(by), _) => sorted(songs, by),
                    (None, Group::Playlist) => as_it_is(songs.to_vec()),
                    (None, Group::Key) => sorted(songs, By::Bpm),
                    (None, Group::Artist | Group::Bpm) => sorted(songs, By::Title),
                }
            }
            What::Matching { key, bpm } => {
                let Some(key) = key else { return Vec::new() };
                // As the prototype: how much the other song must change to reach this tempo.
                let near = |song: &Song| song.bpm.is_some_and(|own| (bpm / own - 1.0).abs() <= MATCHING);
                let goes = |song: &Song| song.key.is_some_and(|own| own.goes_with(key));
                let fits = |id: &SongId| self.song(*id).is_some_and(|song| goes(song) && near(song));
                self.orders.all(by.unwrap_or(By::Bpm), down).into_iter().filter(fits).collect()
            }
            What::These(songs) => {
                let songs: Vec<SongId> = songs.iter().copied().filter(|id| self.song(*id).is_some()).collect();
                by.map(|by| sorted(&songs, by)).unwrap_or_else(|| as_it_is(songs))
            }
            What::Found(typed) => {
                let ranks = self.words.find(typed);
                let rank = |id: &SongId| ranks.get(*id as usize).copied().unwrap_or(search::NOT_FOUND);
                let mut found = self.orders.all(by.unwrap_or(By::Title), by.is_some() && down);
                found.retain(|id| rank(id) != search::NOT_FOUND);
                if by.is_some() {
                    return found;
                }
                // It keeps the order where two are equal.
                found.sort_by_key(rank);
                as_it_is(found)
            }
        }
    }

    pub fn next(&self, typed: &str) -> Next {
        self.words.next(typed)
    }

    /// The big letters while a long list runs under the knob (rule L2). `–` when nobody knows it.
    pub fn letter(&self, id: SongId, by: By, today: u32) -> String {
        const UNKNOWN: &str = "–";
        let Some(song) = self.song(id) else { return String::new() };
        let first = |text: &str| letter_of(&order::key(text));
        match by {
            By::Title => first(&song.title),
            By::Artist if song.artist.trim().is_empty() => UNKNOWN.into(),
            By::Artist => first(&song.artist),
            By::Bpm => song.bpm.map_or(UNKNOWN.into(), whole_bpm),
            By::Key => song.key.map_or(UNKNOWN.into(), key_name),
            By::Added => match song.added.map(|added| today.saturating_sub(added)) {
                None => UNKNOWN,
                Some(0..8) => "This week",
                Some(8..31) => "This month",
                Some(31..366) => "This year",
                Some(_) => "Older",
            }
            .into(),
        }
    }
}

/// The tempo can change this much for a song that matches: 5%.
const MATCHING: f64 = 0.05;

/// The name of a tempo in the list of BPM. What the screen shows decides: 127.97 is shown as 128.0, so it is `128`.
pub fn whole_bpm(bpm: f64) -> String {
    let mut shown = format!("{bpm:.1}");
    shown.truncate(shown.find('.').unwrap_or(shown.len()));
    shown
}

/// The name of a key in the list of keys: `8A`.
pub fn key_name(key: Key) -> String {
    let (number, letter) = key.wheel();
    format!("{number}{letter}")
}

/// The big letter of a name, or `0-9`.
fn letter_of(key: &str) -> String {
    match key.chars().next() {
        Some(first) if first.is_alphabetic() => first.to_uppercase().collect(),
        _ => "0-9".into(),
    }
}

/// Says how many songs it has, and not each of them.
impl fmt::Debug for Catalogue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Catalogue({} songs)", self.songs.len())
    }
}
