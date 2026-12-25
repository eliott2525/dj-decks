//! The songs in each order that a list can have (rule L11).

use crate::{By, Song, SongId};
use decks_store::words;
use std::cmp::Ordering;

/// What a name is sorted by: its words without accents and capitals, and without `The` at the beginning. A name without
/// any letter keeps its signs.
pub fn key(text: &str) -> String {
    let words = words(text);
    match words.split_first() {
        None => text.trim().to_lowercase(),
        Some((first, rest)) if first == "the" && !rest.is_empty() => rest.join(" "),
        Some(_) => words.join(" "),
    }
}

/// One order of all songs.
#[derive(Clone, Default)]
struct Order {
    songs: Vec<SongId>,
    /// Where each song stands in `songs`.
    place: Vec<u32>,
    /// From here on, nobody knows it. These stay last in both directions.
    known: usize,
}

impl Order {
    fn new(songs: Vec<SongId>, known: impl Fn(SongId) -> bool) -> Order {
        let mut place = vec![0; songs.len()];
        for (at, id) in songs.iter().enumerate() {
            if let Some(place) = place.get_mut(*id as usize) {
                *place = at as u32;
            }
        }
        let known = songs.partition_point(|id| known(*id));
        Order { songs, place, known }
    }

    fn place(&self, id: SongId) -> u32 {
        self.place.get(id as usize).copied().unwrap_or(u32::MAX)
    }
}

#[derive(Clone, Default)]
pub struct Orders([Order; 5]);

impl Orders {
    pub fn new(songs: &[Song]) -> Orders {
        // Numbers in place of names, because comparing two numbers is faster.
        let rank = |keys: Vec<String>| {
            let mut sorted: Vec<&String> = keys.iter().collect();
            sorted.sort_unstable();
            sorted.dedup();
            keys.iter().map(|key| sorted.partition_point(|other| *other < key) as u32).collect::<Vec<_>>()
        };
        let titles = rank(songs.iter().map(|song| key(&song.title)).collect());
        let artists = rank(songs.iter().map(|song| key(&song.artist)).collect());
        // What nobody knows comes last: `false` is before `true`.
        let artist = |id: SongId| {
            let song = &songs[id as usize];
            (song.artist.trim().is_empty(), artists[id as usize], titles[id as usize], id)
        };
        let bpm = |id: SongId| songs[id as usize].bpm;
        let wheel = |id: SongId| songs[id as usize].key.map(|key| key.wheel());
        let added = |id: SongId| songs[id as usize].added;
        let unknown_last = |a: bool, b: bool| b.cmp(&a);

        let order = |compare: &dyn Fn(SongId, SongId) -> Ordering, known: &dyn Fn(SongId) -> bool| {
            let mut all: Vec<SongId> = (0..songs.len() as SongId).collect();
            all.sort_unstable_by(|a, b| compare(*a, *b));
            Order::new(all, known)
        };
        let title = |id: SongId| (titles[id as usize], artist(id));
        Orders([
            order(&|a, b| title(a).cmp(&title(b)), &|_| true),
            order(&|a, b| artist(a).cmp(&artist(b)), &|id| !artist(id).0),
            order(
                &|a, b| {
                    let tempo = bpm(a).unwrap_or(0.0).total_cmp(&bpm(b).unwrap_or(0.0));
                    unknown_last(bpm(a).is_some(), bpm(b).is_some()).then(tempo).then_with(|| artist(a).cmp(&artist(b)))
                },
                &|id| bpm(id).is_some(),
            ),
            order(
                &|a, b| {
                    let key = unknown_last(wheel(a).is_some(), wheel(b).is_some()).then(wheel(a).cmp(&wheel(b)));
                    key.then_with(|| artist(a).cmp(&artist(b)))
                },
                &|id| wheel(id).is_some(),
            ),
            // The newest first. `None` is the smallest, so it comes last.
            order(&|a, b| added(b).cmp(&added(a)).then(a.cmp(&b)), &|id| added(id).is_some()),
        ])
    }

    fn by(&self, by: By) -> &Order {
        let [title, artist, bpm, key, added] = &self.0;
        match by {
            By::Title => title,
            By::Artist => artist,
            By::Bpm => bpm,
            By::Key => key,
            By::Added => added,
        }
    }

    pub fn all(&self, by: By, down: bool) -> Vec<SongId> {
        let order = self.by(by);
        let mut songs = order.songs.clone();
        if down {
            songs[..order.known].reverse();
        }
        songs
    }

    /// Only these songs. One that is there twice stays twice.
    pub fn sorted(&self, songs: &[SongId], by: By, down: bool) -> Vec<SongId> {
        let order = self.by(by);
        let mut songs = songs.to_vec();
        songs.sort_unstable_by_key(|id| order.place(*id));
        if down {
            let known = songs.partition_point(|id| (order.place(*id) as usize) < order.known);
            songs[..known].reverse();
        }
        songs
    }
}
