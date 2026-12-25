//! The lists that first show names to choose from.

use crate::order::Orders;
use crate::{By, Group, Name, Playlist, Song, SongId, key_name, whole_bpm};
use decks_store::words;
use std::collections::HashMap;

/// Where songs without an artist are (rule L14).
const NO_ARTIST: &str = "No artist";

/// Names, and the songs behind each of them.
#[derive(Clone, Default)]
struct Lines {
    names: Vec<Name>,
    songs: Vec<Vec<SongId>>,
}

impl Lines {
    fn new(lines: impl IntoIterator<Item = (String, Vec<SongId>)>) -> Lines {
        let (names, songs) = lines.into_iter().map(|(words, songs)| (Name { words, many: songs.len() }, songs)).unzip();
        Lines { names, songs }
    }
}

#[derive(Clone, Default)]
pub struct Groups {
    artist: Lines,
    bpm: Lines,
    key: Lines,
    playlist: Lines,
}

impl Groups {
    pub fn new(songs: &[Song], playlists: Vec<Playlist>, orders: &Orders) -> Groups {
        let exists = |id: &SongId| (*id as usize) < songs.len();
        let playlists = playlists.into_iter().map(|mut list| {
            list.songs.retain(exists);
            (list.name, list.songs)
        });
        Groups {
            artist: artists(songs),
            // These orders have the same names next to each other.
            bpm: runs(songs, orders.all(By::Bpm, false), |song| song.bpm.map(whole_bpm)),
            key: runs(songs, orders.all(By::Key, false), |song| song.key.map(key_name)),
            playlist: Lines::new(playlists),
        }
    }

    fn of(&self, group: Group) -> &Lines {
        match group {
            Group::Artist => &self.artist,
            Group::Bpm => &self.bpm,
            Group::Key => &self.key,
            Group::Playlist => &self.playlist,
        }
    }

    pub fn names(&self, group: Group) -> &[Name] {
        &self.of(group).names
    }

    pub fn behind(&self, group: Group, name: usize) -> &[SongId] {
        self.of(group).songs.get(name).map(Vec::as_slice).unwrap_or_default()
    }
}

fn runs(songs: &[Song], order: Vec<SongId>, name: impl Fn(&Song) -> Option<String>) -> Lines {
    let mut lines: Vec<(String, Vec<SongId>)> = Vec::new();
    for id in order {
        let Some(name) = songs.get(id as usize).and_then(&name) else { continue };
        match lines.last_mut() {
            Some((last, list)) if *last == name => list.push(id),
            _ => lines.push((name, vec![id])),
        }
    }
    Lines::new(lines)
}

/// Two artists that only differ in capitals are one, written as in most of the songs. Accents tell them apart, because
/// there are two artists whose names only differ in one.
fn artists(songs: &[Song]) -> Lines {
    let mut by_name: HashMap<String, Vec<SongId>> = HashMap::new();
    for (id, song) in (0..).zip(songs) {
        by_name.entry(song.artist.trim().to_lowercase()).or_default().push(id);
    }
    let nobody = by_name.remove("");
    let mut lines: Vec<(String, String, Vec<SongId>)> = by_name
        .into_values()
        .map(|list| {
            let words = written(songs, &list);
            (name_key(&words), words, list)
        })
        .collect();
    lines.sort_unstable();
    let known = lines.into_iter().map(|(_, words, list)| (words, list));
    Lines::new(known.chain(nobody.map(|list| (NO_ARTIST.to_string(), list))))
}

/// As [`order::key`], but a sign that stands alone counts: `Ann & Bob` comes before `Ann Abel`, as in the prototype.
fn name_key(name: &str) -> String {
    let alone = |part: &str| words(part).is_empty();
    let parts: Vec<String> = name
        .split_whitespace()
        .map(|part| if alone(part) { part.to_lowercase() } else { words(part).join(" ") })
        .collect();
    let key = parts.join(" ");
    key.strip_prefix("the ").map(str::to_string).unwrap_or(key)
}

/// The way that most of these songs write their artist, and of two the first one.
fn written(songs: &[Song], list: &[SongId]) -> String {
    let artist = |id: &SongId| songs.get(*id as usize).map(|song| song.artist.trim()).unwrap_or_default();
    let mut ways: Vec<(&str, usize)> = Vec::new();
    for way in list.iter().map(artist) {
        match ways.iter_mut().find(|(other, _)| *other == way) {
            Some((_, many)) => *many += 1,
            None => ways.push((way, 1)),
        }
    }
    let most = ways.iter().map(|(_, many)| *many).max();
    ways.iter().find(|(_, many)| Some(*many) == most).map(|(way, _)| way.to_string()).unwrap_or_default()
}
