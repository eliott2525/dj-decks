//! How a list remembers where it was, also when the same stick comes back with other numbers for its songs.
use crate::kind::Kind;
use deck_catalogue::{Catalogue, Name, Song, SongId};
use std::collections::{HashMap, HashSet};

/// A name in a list of names. Two playlists can have the same one: `nth` counts them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NameOf {
    pub words: String,
    pub nth: usize,
}

impl NameOf {
    pub fn at(names: &[Name], kind: Kind, at: usize) -> Option<NameOf> {
        let words = names.get(at)?.words.clone();
        // Only playlists can have the same name twice.
        let nth = if kind == Kind::Playlist { names[..at].iter().filter(|n| n.words == words).count() } else { 0 };
        Some(NameOf { words, nth })
    }

    pub fn find(&self, names: &[Name]) -> Option<usize> {
        names.iter().enumerate().filter(|(_, n)| n.words == self.words).nth(self.nth).map(|(at, _)| at)
    }
}

/// Which list it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Which {
    Kind(Kind),
    Behind(Kind, NameOf),
    Search,
}

/// A song, with what it is called, because its number only counts for one reading of the source.
#[derive(Debug, Clone, PartialEq)]
pub struct SongOf {
    pub id: Option<SongId>,
    pub reading: u64,
    pub title: String,
    pub artist: String,
}

impl SongOf {
    pub fn new(id: Option<SongId>, reading: u64, song: &Song) -> SongOf {
        SongOf { id, reading, title: song.title.clone(), artist: song.artist.clone() }
    }

    fn is(&self, song: &Song) -> bool {
        song.title == self.title && song.artist == self.artist
    }

    /// Its number now, as far as that is known without looking through all songs.
    fn quick(&self, all: &Catalogue, reading: u64) -> Option<SongId> {
        let id = self.id?;
        let song = all.song(id)?;
        (self.reading == reading || self.is(song)).then_some(id)
    }
}

/// The row that was chosen in a list.
#[derive(Debug, Clone, PartialEq)]
pub enum Chosen {
    Name(NameOf),
    Song(SongOf),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    pub chosen: Chosen,
    /// Where it stood on the screen, and in the list.
    pub row: usize,
    pub at: usize,
    pub reading: u64,
}

impl Kept {
    pub fn find(&self, names: &[Name], songs: &[SongId], all: &Catalogue, reading: u64) -> Option<usize> {
        // A song can stand in a playlist twice: the one next to the old place is meant.
        let nearest = |is: &dyn Fn(SongId) -> bool| {
            let found = songs.iter().enumerate().filter(|(_, id)| is(**id)).map(|(at, _)| at);
            found.min_by_key(|at| at.abs_diff(self.at))
        };
        match &self.chosen {
            Chosen::Name(name) => name.find(names),
            Chosen::Song(song) => match song.quick(all, reading) {
                Some(id) => nearest(&|other| other == id),
                None => nearest(&|other| all.song(other).is_some_and(|s| song.is(s))),
            },
        }
    }
}

/// The songs that were on the deck, the newest first.
#[derive(Debug, Default)]
pub struct History {
    all: Vec<SongOf>,
    /// The number of the last load that was seen.
    load: Option<u64>,
    /// Those that the source has, by their numbers.
    pub ids: Vec<SongId>,
    pub green: HashSet<SongId>,
}

/// More than anybody plays in a night. The list shows the last 100, as on the prototype.
const MOST: usize = 1000;
const SHOWN: usize = 100;

impl History {
    /// Says whether another track landed on the deck.
    pub fn see(&mut self, load: u64, id: Option<SongId>, song: &Song, all: &Catalogue, reading: u64) -> bool {
        if self.load == Some(load) {
            return false;
        }
        self.load = Some(load);
        let new = SongOf::new(id, reading, song);
        self.all.retain(|old| match (id, old.quick(all, reading)) {
            (Some(new), Some(old)) => new != old,
            _ => (&old.title, &old.artist) != (&new.title, &new.artist),
        });
        self.all.insert(0, new);
        self.all.truncate(MOST);
        self.number(all, reading);
        true
    }

    /// Finds the numbers of the songs again, after the source has changed.
    pub fn number(&mut self, all: &Catalogue, reading: u64) {
        let lost: HashSet<(String, String)> = self
            .all
            .iter()
            .filter(|song| song.quick(all, reading).is_none())
            .map(|song| (song.title.clone(), song.artist.clone()))
            .collect();
        let mut found: HashMap<(&str, &str), SongId> = HashMap::new();
        if !lost.is_empty() {
            let titles: HashSet<&str> = lost.iter().map(|(title, _)| title.as_str()).collect();
            for (id, song) in (0..).zip(all.songs()) {
                if titles.contains(song.title.as_str()) {
                    found.entry((&song.title, &song.artist)).or_insert(id);
                }
            }
        }
        for song in &mut self.all {
            let id = song.quick(all, reading).or_else(|| found.get(&(&*song.title, &*song.artist)).copied());
            if id.is_some() {
                (song.id, song.reading) = (id, reading);
            }
        }
        let here = |song: &SongOf| song.quick(all, reading);
        self.ids = self.all.iter().filter_map(here).take(SHOWN).collect();
        self.green = self.all.iter().filter_map(here).collect();
    }
}
